// ! Account: sign in with Discord or Google through Supabase Auth, and keep ! this app's settings in the Supabase project the old app used. ! ! - Sign-in: the browser opens Supabase's authorize page (PKCE); a loopback ! server on `localhost:5252`, the redirect that project already allows, ! receives the code, which is exchanged for a session here. ! - The session is kept encrypted with DPAPI (`vault`) and refreshed on use. ! Supabase itself (sign-in, refresh, signed-in requests) is ! `myle_vault::account`, shared with MYLE Passwords for phones. ! - Settings live in `user_settings.data` under their own key (`DATA_KEY`), ! next to whatever the old app stored there, which is left untouched. ! - The owner-only pages (`owner`) open for a verdict this side gets from ! Supabase about the signed-in user, never for anything the page says.
mod oauth;
mod settings_sync;
pub(crate) mod owner;
pub(crate) mod vault;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Notify;
use crate::download::err;
pub use myle_vault::account::{Cloud, Profile, Provider};
use myle_vault::account::{SUPABASE_ANON_KEY, SUPABASE_URL, Session, now, renew};
/// Allowed as a redirect URL in the Supabase project (used by the old app).
const REDIRECT_PORT: u16 = 5252;
const REDIRECT_URL: &str = "http://localhost:5252";
const TABLE: &str = "user_settings";
/// This app's settings inside the row's `data` object.
const DATA_KEY: &str = "v7";
const VAULT_FILE: &str = "account.bin";
/// The owner verdict (`owner::Verdict`), sealed like the session.
const ACCESS_FILE: &str = "account-access.bin";
/// Tells the page that the owner-only pages opened or closed.
pub(crate) const ACCESS_EVENT: &str = "account-access";
const USER_AGENT: &str = "MakeYourLifeEasier-Account";
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
#[derive(Default)]
struct Inner {
    session: Option<Session>,
    loaded: bool,
    signing_in: Option<Arc<Notify>>,
    verdict: Option<owner::Verdict>,
    verdict_loaded: bool,
}
/// The session, and a gate that lets one refresh run at a time.
#[derive(Clone, Default)]
pub struct AccountState(Arc<Mutex<Inner>>, Arc<tokio::sync::Mutex<()>>);
impl AccountState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
    /// The session from disk, read once per run.
    fn session(&self, app: &AppHandle) -> Option<Session> {
        let mut inner = self.lock();
        if !inner.loaded {
            inner.loaded = true;
            inner.session = vault_path(app)
                .ok()
                .and_then(|path| vault::load(&path))
                .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        }
        inner.session.clone()
    }
    fn store(&self, app: &AppHandle, session: Option<Session>) -> Result<(), String> {
        let path = vault_path(app)?;
        match &session {
            Some(session) => vault::save(&path, &serde_json::to_vec(session).map_err(err)?)?,
            None => vault::remove(&path),
        }
        let was_owner = self.is_owner(app);
        {
            let mut inner = self.lock();
            // A verdict is only ever about the user it was checked for.
            let same_user = matches!(
                (&session, &inner.verdict),
                (Some(session), Some(verdict)) if session.profile.id == verdict.user_id
            );
            inner.session = session;
            inner.loaded = true;
            if !same_user {
                inner.verdict = None;
                inner.verdict_loaded = true;
                remove_verdict();
            }
        }
        self.announce(app, was_owner);
        Ok(())
    }
    /// The saved verdict, read once per run.
    fn verdict(&self) -> Option<owner::Verdict> {
        let mut inner = self.lock();
        if !inner.verdict_loaded {
            inner.verdict_loaded = true;
            inner.verdict = access_path()
                .ok()
                .and_then(|path| vault::load(&path))
                .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        }
        inner.verdict.clone()
    }
    fn set_verdict(&self, app: &AppHandle, verdict: owner::Verdict) {
        let was_owner = self.is_owner(app);
        if let Ok(path) = access_path()
            && let Ok(bytes) = serde_json::to_vec(&verdict)
        {
            let _ = vault::save(&path, &bytes);
        }
        {
            let mut inner = self.lock();
            inner.verdict = Some(verdict);
            inner.verdict_loaded = true;
        }
        self.announce(app, was_owner);
    }
    /// Whether the signed-in user is the owner, by the last verdict from
    /// Supabase. No network: the invoke handler asks this for every command.
    pub(crate) fn is_owner(&self, app: &AppHandle) -> bool {
        let Some(session) = self.session(app) else {
            return false;
        };
        self.verdict()
            .is_some_and(|verdict| verdict.admits(&session.profile.id, now()))
    }
    /// Tells the page when the owner-only pages open or close; on closing,
    /// stops whatever they still run.
    fn announce(&self, app: &AppHandle, was_owner: bool) {
        let owner = self.is_owner(app);
        if owner == was_owner {
            return;
        }
        if !owner {
            stop_owner_only_work(app);
        }
        if let Some(state) = app.try_state::<crate::steam_automation::commands::SteamAutomationState>() {
            state.wake();
        }
        let _ = app.emit(ACCESS_EVENT, owner);
    }
}
/// Stops the owner-only pages' builds, releases, backups and comparisons.
fn stop_owner_only_work(app: &AppHandle) {
    if let Some(state) = app.try_state::<crate::github_releases::GithubReleasesState>() {
        state.cancel_all();
    }
    if let Some(state) = app.try_state::<crate::steam_automation::commands::SteamAutomationState>() {
        state.stop_all();
    }
    if let Some(state) = app.try_state::<crate::project_backups::ProjectBackupsState>() {
        state.cancel(None);
        state.cancel_preview();
    }
}
fn access_path() -> Result<PathBuf, String> {
    Ok(crate::storage::roaming_dir()?.join(ACCESS_FILE))
}
fn remove_verdict() {
    if let Ok(path) = access_path() {
        vault::remove(&path);
    }
}
fn vault_path(app: &AppHandle) -> Result<PathBuf, String> {
    let _ = app;
    Ok(crate::storage::roaming_dir()?.join(VAULT_FILE))
}
fn client() -> Result<reqwest::Client, String> {
    crate::download::http_client(USER_AGENT)
}
/// `None` when nobody is signed in.
pub(crate) async fn cloud(app: &AppHandle) -> Result<Option<Cloud>, String> {
    let state = app.state::<AccountState>();
    if state.session(app).is_none() {
        return Ok(None);
    }
    let session = fresh_session(app, &state).await?;
    Ok(Some(Cloud::new(&session, client()?)))
}
/// Asks Supabase who the session's user is and keeps the verdict. When
/// Supabase can't be reached, the last verdict stands (within its grace).
async fn check_owner(app: &AppHandle, state: &AccountState, force: bool) -> bool {
    let Some(session) = state.session(app) else {
        return false;
    };
    if !force
        && state
            .verdict()
            .is_some_and(|verdict| verdict.is_recent(&session.profile.id, now()))
    {
        return state.is_owner(app);
    }
    let Ok(session) = fresh_session(app, state).await else {
        // Signed out by a refused refresh, or offline.
        return state.is_owner(app);
    };
    match fetch_user(&session).await {
        Ok(Some(user)) => {
            let same_user =
                user.get("id").and_then(Value::as_str) == Some(session.profile.id.as_str());
            state.set_verdict(
                app,
                owner::Verdict {
                    user_id: session.profile.id.clone(),
                    owner: same_user && owner::is_owner(&user),
                    checked_at: now(),
                },
            );
        }
        // Supabase refused the token: not the owner until a sign-in says so.
        Ok(None) => state.set_verdict(
            app,
            owner::Verdict {
                user_id: session.profile.id.clone(),
                owner: false,
                checked_at: now(),
            },
        ),
        Err(_) => {}
    }
    state.is_owner(app)
}
/// Supabase's user object for the session (`Ok(None)`: the token was
/// refused). Supabase checks the token; nothing here is taken on trust.
async fn fetch_user(session: &Session) -> Result<Option<Value>, String> {
    let response = client()?
        .get(format!("{SUPABASE_URL}/auth/v1/user"))
        .header("apikey", SUPABASE_ANON_KEY)
        .bearer_auth(&session.access_token)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(err)?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(format!("Supabase answered {status}"));
    }
    response.json().await.map(Some).map_err(err)
}
// --------------------------------------------------------------------------- Commands
/// Whether the owner-only pages are open. Checks with Supabase again when
/// the last check is more than a few minutes old (or `recheck`).
#[tauri::command]
pub async fn account_access(
    app: AppHandle,
    state: State<'_, AccountState>,
    recheck: Option<bool>,
) -> Result<bool, String> {
    Ok(check_owner(&app, &state, recheck.unwrap_or(false)).await)
}
/// The signed-in profile, if any. Reads the saved session; no network.
#[tauri::command(async)]
pub fn account_profile(app: AppHandle, state: State<'_, AccountState>) -> Option<Profile> {
    state.session(&app).map(|session| session.profile)
}
/// Signs in with the provider in the browser and returns who signed in.
#[tauri::command]
pub async fn account_sign_in(
    app: AppHandle,
    state: State<'_, AccountState>,
    provider: Provider,
    refresh_picture: Option<bool>,
) -> Result<Profile, String> {
    let cancel = Arc::new(Notify::new());
    let refresh_account = {
        let _session_gate = state.1.lock().await;
        let account = if refresh_picture.unwrap_or(false) {
            let profile = state.session(&app).map(|session| session.profile);
            let discord = profile
                .filter(|profile| {
                    provider.id() == "discord" && profile.provider.as_deref() == Some("discord")
                })
                .ok_or("Sign in with Discord to refresh its picture.")?;
            Some(discord.id)
        } else {
            None
        };
        let mut inner = state.lock();
        if inner.signing_in.is_some() {
            return Err("A sign-in is already waiting for the browser.".into());
        }
        inner.signing_in = Some(cancel.clone());
        account
    };
    let result = sign_in(&app, &state, provider, &cancel, refresh_account.as_deref()).await;
    {
        let mut inner = state.lock();
        if inner.signing_in.as_ref().is_some_and(|active| Arc::ptr_eq(active, &cancel)) {
            inner.signing_in = None;
        }
    }
    let profile = result?;
    check_owner(&app, &state, true).await;
    // Keep the browser foregrounded on the sign-in completion page.
    Ok(profile)
}
/// Stops waiting for the browser (the user closed the tab, changed their mind).
#[tauri::command]
pub async fn account_cancel_sign_in(state: State<'_, AccountState>) -> Result<(), String> {
    let _session_gate = state.1.lock().await;
    cancel_browser_sign_in(&state);
    Ok(())
}

fn cancel_browser_sign_in(state: &AccountState) {
    if let Some(cancel) = state.lock().signing_in.take() {
        cancel.notify_one();
    }
}
#[tauri::command]
pub async fn account_sign_out(app: AppHandle, state: State<'_, AccountState>) -> Result<(), String> {
    let _session_gate = state.1.lock().await;
    cancel_browser_sign_in(&state);
    if let Some(session) = state.session(&app) {
        // Revokes this PC's session only (`global` signed the phone out too);
        // the local sign-out happens regardless.
        myle_vault::account::logout_local(&client()?, &session).await;
    }
    state.store(&app, None)
}
/// This app's settings from the cloud, or `None` when none are saved yet.
#[tauri::command]
pub async fn account_pull(
    app: AppHandle,
    state: State<'_, AccountState>,
) -> Result<Option<Value>, String> {
    let session = fresh_session(&app, &state).await?;
    let row = read_row(&session).await?;
    if let Some(ref data) = row {
        sync_ai_keys_from_cloud_data(data);
    }
    Ok(row.and_then(settings_sync::read))
}
/// Saves this app's settings to the cloud, keeping the rest of the row.
#[tauri::command]
pub async fn account_push(
    app: AppHandle,
    state: State<'_, AccountState>,
    settings: Value,
) -> Result<(), String> {
    if !settings.is_object() {
        return Err("Settings must be an object.".into());
    }
    let session = fresh_session(&app, &state).await?;
    // Compare-and-swap: the row is replaced only if it is still the one read
    // (another PC's push in between, its GitHub Releases projects say, is
    // merged in on the next try instead of being overwritten).
    for _ in 0..4 {
        let seen = read_row_at(&session).await?;
        let (row, seen_at) = match seen {
            Some((data, at)) => (Some(data), Some(at)),
            None => (None, None),
        };
        let data = settings_sync::write(row, settings.clone())?;
        let mut body = serde_json::json!({
            "data": data,
            "updated_at": iso8601(now()),
        });
        let request = match seen_at.as_ref().and_then(Value::as_str) {
            Some(at) => {
                let url = reqwest::Url::parse_with_params(
                    &format!("{SUPABASE_URL}/rest/v1/{TABLE}"),
                    &[("user_id", format!("eq.{}", session.profile.id)), ("updated_at", format!("eq.{at}"))],
                )
                .map_err(err)?;
                client()?.patch(url).header("Prefer", "return=representation")
            }
            None => {
                body["user_id"] = session.profile.id.clone().into();
                client()?
                    .post(format!("{SUPABASE_URL}/rest/v1/{TABLE}"))
                    .header("Prefer", "return=representation")
            }
        };
        let response = request
            .header("apikey", SUPABASE_ANON_KEY)
            .bearer_auth(&session.access_token)
            .json(&body)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(err)?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        // Another PC created the row first (409), or changed it since it was
        // read (no row matched): read again and merge.
        if status == reqwest::StatusCode::CONFLICT || (status.is_success() && text.trim() == "[]") {
            continue;
        }
        if !status.is_success() {
            return Err(format!("The cloud did not accept the settings ({status})."));
        }
        return Ok(());
    }
    Err("The cloud settings kept changing while saving. Try again.".into())
}
/// Saves or removes an AI provider key in the cloud (Supabase `user_settings`),
/// storing it under `data.githubReleases.aiKeys.<provider>`.
pub(crate) async fn set_ai_key_in_cloud(
    app: &AppHandle,
    provider: crate::github_releases::ai::ProviderId,
    key: Option<&str>,
) -> Result<(), String> {
    let state = app.state::<AccountState>();
    if state.session(app).is_none() {
        return Ok(());
    }
    let session = fresh_session(app, &state).await?;
    for _ in 0..4 {
        let seen = read_row_at(&session).await?;
        let (mut data, seen_at) = match seen {
            Some((data, at)) => (data.as_object().cloned().unwrap_or_default(), Some(at)),
            None => (serde_json::Map::new(), None),
        };
        let mut gh = data
            .get("githubReleases")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut ai_keys = gh
            .get("aiKeys")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        match key {
            Some(k) => {
                ai_keys.insert(provider.as_str().to_string(), serde_json::json!(k));
            }
            None => {
                ai_keys.remove(provider.as_str());
            }
        }
        gh.insert("aiKeys".to_string(), Value::Object(ai_keys));
        gh.insert("updatedAt".to_string(), serde_json::json!(iso8601(now())));
        data.insert("githubReleases".to_string(), Value::Object(gh));

        let mut body = serde_json::json!({
            "data": Value::Object(data),
            "updated_at": iso8601(now()),
        });
        let request = match seen_at.as_ref().and_then(Value::as_str) {
            Some(at) => {
                let url = reqwest::Url::parse_with_params(
                    &format!("{SUPABASE_URL}/rest/v1/{TABLE}"),
                    &[("user_id", format!("eq.{}", session.profile.id)), ("updated_at", format!("eq.{at}"))],
                )
                .map_err(err)?;
                client()?.patch(url).header("Prefer", "return=representation")
            }
            None => {
                body["user_id"] = session.profile.id.clone().into();
                client()?
                    .post(format!("{SUPABASE_URL}/rest/v1/{TABLE}"))
                    .header("Prefer", "return=representation")
            }
        };
        let response = request
            .header("apikey", SUPABASE_ANON_KEY)
            .bearer_auth(&session.access_token)
            .json(&body)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(err)?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if status == reqwest::StatusCode::CONFLICT || (status.is_success() && text.trim() == "[]") {
            continue;
        }
        if !status.is_success() {
            return Err(format!("The cloud did not accept the AI key ({status})."));
        }
        return Ok(());
    }
    Err("The cloud settings kept changing while saving AI key. Try again.".into())
}
/// Pulls and restores any AI keys from cloud `user_settings` data into local DPAPI
/// if they are not already set locally.
pub(crate) fn sync_ai_keys_from_cloud_data(data: &Value) {
    use crate::github_releases::{ai::ProviderId, secrets};
    let Some(ai_keys) = data.pointer("/githubReleases/aiKeys").and_then(Value::as_object) else {
        return;
    };
    for (provider_name, key_val) in ai_keys {
        if let Some(key_str) = key_val.as_str()
            && let Some(provider) = ProviderId::from_str(provider_name)
            && secrets::ai_key(provider).is_none()
            // Only something shaped like a key, as when it is typed in.
            && let Ok(key) = secrets::check_secret(key_str, "key")
        {
            let _ = secrets::save_ai_key(provider, &key);
        }
    }
}
/// Pulls AI keys from the cloud if a session exists and restores any missing locally.
pub(crate) async fn pull_ai_keys_from_cloud(app: &AppHandle) {
    let state = app.state::<AccountState>();
    if state.session(app).is_none() {
        return;
    }
    if let Ok(session) = fresh_session(app, &state).await
        && let Ok(Some(data)) = read_row(&session).await
    {
        sync_ai_keys_from_cloud_data(&data);
    }
}
// --------------------------------------------------------------------------- Sign-in
fn verify_picture_account(
    expected: &str,
    current: Option<&Profile>,
    renewed: &Profile,
) -> Result<(), &'static str> {
    if current.is_some_and(|profile| {
        profile.id == expected && profile.provider.as_deref() == Some("discord")
    }) && renewed.id == expected && renewed.provider.as_deref() == Some("discord")
    {
        Ok(())
    } else {
        Err("Choose the Discord account already connected to MYLE.")
    }
}

async fn sign_in(
    app: &AppHandle,
    state: &AccountState,
    provider: Provider,
    cancel: &Arc<Notify>,
    refresh_account: Option<&str>,
) -> Result<Profile, String> {
    // Listen before the browser opens, so the redirect cannot arrive first.
    let loopback = oauth::Loopback::bind(REDIRECT_PORT).await?;
    let (verifier, challenge) = myle_vault::account::pkce_pair();
    let authorize = myle_vault::account::authorize_url(provider, REDIRECT_URL, &challenge)?;
    tauri_plugin_opener::open_url(authorize.as_str(), None::<&str>).map_err(err)?;
    let callback = tokio::select! {
        callback = loopback.next_callback() => callback,
        _ = cancel.notified() => return Err("Sign-in was cancelled.".into()),
        _ = tokio::time::sleep(SIGN_IN_TIMEOUT) => {
            return Err("Sign-in timed out. Try again.".into());
        }
    };
    let result = async {
        let code = callback.code()?;
        let client = client()?;
        let session = tokio::select! {
            biased;
            _ = cancel.notified() => return Err("Sign-in was cancelled.".into()),
            result = myle_vault::account::exchange_code(&client, code, &verifier) => result?,
        };
        let session_gate = state.1.lock().await;
        let waiting = state
            .lock()
            .signing_in
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, cancel));
        let verified = if !waiting {
            Err("Sign-in was cancelled.")
        } else if let Some(expected) = refresh_account {
            let current = state.session(app);
            verify_picture_account(
                expected,
                current.as_ref().map(|session| &session.profile),
                &session.profile,
            )
        } else {
            Ok(())
        };
        if let Err(error) = verified {
            drop(session_gate);
            myle_vault::account::logout_local(&client, &session).await;
            return Err(error.into());
        }
        let profile = session.profile.clone();
        state.store(app, Some(session))?;
        Ok(profile)
    }.await;
    callback.finish(result.is_ok()).await;
    result
}
/// A session with at least a minute left, refreshed (and saved) if needed.
async fn fresh_session(app: &AppHandle, state: &AccountState) -> Result<Session, String> {
    renew(
        &state.1,
        || state.session(app),
        |session| state.store(app, session),
        |token| async move {
            let client = client().map_err(myle_vault::account::TokenError::Network)?;
            myle_vault::account::refresh(&client, token).await
        },
    )
    .await
}
// --------------------------------------------------------------------------- user_settings
/// The row's whole `data` object, or `None` when the user has no row yet.
async fn read_row(session: &Session) -> Result<Option<Value>, String> {
    Ok(read_row_at(session).await?.map(|(data, _)| data))
}
/// The row's data and its `updated_at` as the database wrote it (the
/// compare-and-swap of `account_push` names it back exactly).
async fn read_row_at(session: &Session) -> Result<Option<(Value, Value)>, String> {
    let url = reqwest::Url::parse_with_params(
        &format!("{SUPABASE_URL}/rest/v1/{TABLE}"),
        &[
            ("select", "data,updated_at".to_string()),
            ("user_id", format!("eq.{}", session.profile.id)),
        ],
    )
    .map_err(err)?;
    let rows: Vec<Value> = client()?
        .get(url)
        .header("apikey", SUPABASE_ANON_KEY)
        .bearer_auth(&session.access_token)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(|e| format!("The cloud settings could not be read: {e}"))?
        .json()
        .await
        .map_err(err)?;
    Ok(rows.into_iter().next().and_then(|mut row| {
        let updated = row.get_mut("updated_at").map(Value::take).unwrap_or(Value::Null);
        row.get_mut("data").map(Value::take).map(|data| (data, updated))
    }))
}
/// `2026-09-27T12:34:56Z` from Unix seconds (UTC), for `updated_at`.
fn iso8601(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picture_refresh_only_updates_the_active_discord_account() {
        let original = Profile {
            id: "first".into(),
            name: None,
            email: None,
            avatar_url: None,
            provider: Some("discord".into()),
        };
        let mut renewed = original.clone();
        renewed.avatar_url = Some("https://example.test/new.png".into());
        assert!(verify_picture_account("first", Some(&original), &renewed).is_ok());

        let mut other = renewed.clone();
        other.id = "second".into();
        assert!(verify_picture_account("first", Some(&original), &other).is_err());
        assert!(verify_picture_account("first", Some(&other), &renewed).is_err());
        assert!(verify_picture_account("first", None, &renewed).is_err());
        renewed.provider = Some("google".into());
        assert!(verify_picture_account("first", Some(&original), &renewed).is_err());
    }

    #[test]
    fn timestamps_are_iso_8601_utc() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso8601(1_790_462_096), "2026-09-26T22:34:56Z");
    }
}
