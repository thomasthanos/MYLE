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
use crate::github_releases::ai::ProviderId;
use crate::github_releases::{secrets, store};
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
/// Tells the page that this PC was signed out, by the user or not.
const SIGNED_OUT_EVENT: &str = "account-signed-out";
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
        if let Some((_, session)) = trial() {
            return Some(session);
        }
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
        crate::tray::renew(app);
        let _ = app.emit(ACCESS_EVENT, owner);
    }
}
/// Stops the owner-only pages' builds, releases, backups and comparisons, and closes the Touch Dashboard.
fn stop_owner_only_work(app: &AppHandle) {
    crate::touch_dashboard::close(app);
    crate::touch_dashboard::leave_discord(app);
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
    Ok(crate::storage::account_dir()?.join(ACCESS_FILE))
}
fn remove_verdict() {
    if let Ok(path) = access_path() {
        vault::remove(&path);
    }
}
fn vault_path(app: &AppHandle) -> Result<PathBuf, String> {
    let _ = app;
    Ok(crate::storage::account_dir()?.join(VAULT_FILE))
}
fn client() -> Result<reqwest::Client, String> {
    crate::download::http_client(USER_AGENT)
}
/// Debug copies only (`MYLE_COPY`): `MYLE_ACCOUNT=<address>,<user id>,<name>`
/// signs one in to a made-up account at that address, so sharing can be tried
/// between several of them with nobody's real one.
#[cfg(debug_assertions)]
fn trial() -> Option<(String, Session)> {
    crate::one_copy::trial()?;
    let account = std::env::var("MYLE_ACCOUNT").ok()?;
    let [address, id, name] = account.split(',').collect::<Vec<_>>().try_into().ok()?;
    let profile = Profile { id: id.into(), name: Some(name.into()), email: None, avatar_url: None, other_pictures: Vec::new(), provider: None };
    Some((address.into(), Session { access_token: id.into(), refresh_token: String::new(), expires_at: u64::MAX, profile }))
}
#[cfg(not(debug_assertions))]
fn trial() -> Option<(String, Session)> {
    None
}
/// The account's address.
fn base() -> String {
    trial().map_or_else(|| SUPABASE_URL.into(), |(address, _)| address)
}
/// What others are to know the signed-in user by.
pub(crate) fn name(app: &AppHandle) -> String {
    let state = app.state::<AccountState>();
    state.session(app).map(|session| session.profile.called()).unwrap_or_default()
}

/// `None` when nobody is signed in.
pub(crate) async fn cloud(app: &AppHandle) -> Result<Option<Cloud>, String> {
    let state = app.state::<AccountState>();
    if state.session(app).is_none() {
        return Ok(None);
    }
    #[cfg(debug_assertions)]
    if let Some((address, session)) = trial() {
        return Ok(Some(Cloud::at(&address, &session.profile.id)));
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
        .get(format!("{}/auth/v1/user", base()))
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
pub fn account_profile(app: AppHandle, state: State<'_, AccountState>) -> Result<Option<Profile>, String> {
    crate::storage::account_dir()?;
    Ok(state.session(&app).map(|session| session.profile))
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
            let profile = state
                .session(&app)
                .map(|session| session.profile)
                .filter(|profile| profile.provider.as_deref() == Some(provider.id()))
                .ok_or("Sign in the way you did before to refresh the picture.")?;
            Some(profile.id)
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
pub async fn account_sign_out(app: AppHandle) -> Result<(), String> {
    sign_out(&app).await
}
/// Signs this PC out, whoever asked for it, and tells the page.
pub(crate) async fn sign_out(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AccountState>();
    let _session_gate = state.1.lock().await;
    cancel_browser_sign_in(&state);
    if let Some(session) = state.session(app) {
        // Revokes this PC's session only (`global` signed the phone out too);
        // the local sign-out happens regardless.
        myle_vault::account::logout_local(&client()?, &session).await;
        // The next account may have keys of its own.
        note_ai_keys(|ai| ai.keys_leaving.clear());
    }
    state.store(app, None)?;
    let _ = app.emit(SIGNED_OUT_EVENT, ());
    Ok(())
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
        take_ai_keys(&app, data);
        if has_readable_ai_keys(data) {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { settle_ai_keys(&app).await });
        }
    }
    crate::subtitle_translator::watched::account_pulled(&app, row.as_ref());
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
    change_row(&session, "settings", |row| settings_sync::write(row, settings.clone())).await
}
/// Changes the user's row. Compare-and-swap: it is replaced only if it is still
/// the one read; another PC's change in between (its GitHub Releases projects,
/// say) is read, and `change` is made again on top of it.
async fn change_row(
    session: &Session,
    what: &str,
    change: impl Fn(Option<Value>) -> Result<Value, String>,
) -> Result<(), String> {
    for _ in 0..4 {
        let (row, seen_at) = match read_row_at(session).await? {
            Some((data, at)) => (Some(data), Some(at)),
            None => (None, None),
        };
        let mut body = serde_json::json!({
            "data": change(row)?,
            "updated_at": iso8601(now()),
        });
        let request = match seen_at.as_ref().and_then(Value::as_str) {
            Some(at) => {
                let url = reqwest::Url::parse_with_params(
                    &format!("{}/rest/v1/{TABLE}", base()),
                    &[("user_id", format!("eq.{}", session.profile.id)), ("updated_at", format!("eq.{at}"))],
                )
                .map_err(err)?;
                client()?.patch(url)
            }
            None => {
                body["user_id"] = session.profile.id.clone().into();
                client()?.post(format!("{}/rest/v1/{TABLE}", base()))
            }
        };
        let response = request
            .header("Prefer", "return=representation")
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
            return Err(format!("The cloud did not accept the {what} ({status})."));
        }
        return Ok(());
    }
    Err(format!("Your account kept changing while the {what} were being saved. Try again."))
}
/// Who is signed in, by id. Reads the saved session; no network.
pub(crate) fn user_id(app: &AppHandle) -> Option<String> {
    app.state::<AccountState>().session(app).map(|session| session.profile.id)
}
/// One page's own part of the user's row, next to the app's settings.
pub(crate) async fn section(app: &AppHandle, name: &str) -> Result<Option<Value>, String> {
    let session = fresh_session(app, &app.state::<AccountState>()).await?;
    Ok(read_row(&session).await?.and_then(|mut row| row.get_mut(name).map(Value::take)))
}
/// Changes that part and leaves the rest of the row as it is. Nothing happens
/// while nobody is signed in.
pub(crate) async fn change_section(
    app: &AppHandle,
    name: &str,
    change: impl Fn(Option<Value>) -> Value,
) -> Result<(), String> {
    let state = app.state::<AccountState>();
    if state.session(app).is_none() {
        return Ok(());
    }
    let session = fresh_session(app, &state).await?;
    change_row(&session, "settings", |row| {
        let mut data = row.and_then(|value| value.as_object().cloned()).unwrap_or_default();
        let section = change(data.remove(name));
        data.insert(name.to_string(), section);
        Ok(Value::Object(data))
    })
    .await
}
/// The AI keys in the user's row (`data.githubReleases.aiKeys.<provider>`),
/// each sealed with the password vault's key (`{ vault, sealed }`): the
/// account, or anyone who reaches it, sees that there is one and no more.
/// Without an open vault a key stays on this PC.
type AiKeys = serde_json::Map<String, Value>;
fn ai_key_name(provider: ProviderId) -> String {
    format!("ai-key|{}", provider.as_str())
}
fn sealed_ai_key(app: &AppHandle, provider: ProviderId, key: &str) -> Option<Value> {
    let passwords = app.state::<crate::passwords::PasswordsState>();
    let (vault, sealed) = passwords.seal_secret(&ai_key_name(provider), key.as_bytes())?;
    Some(serde_json::json!({ "vault": vault, "sealed": sealed }))
}
fn ai_keys_of(data: &Value) -> Option<&AiKeys> {
    data.pointer("/githubReleases/aiKeys").and_then(Value::as_object)
}
/// Whether the account has keys as they were kept before: readable.
fn has_readable_ai_keys(data: &Value) -> bool {
    ai_keys_of(data).is_some_and(|keys| keys.values().any(Value::is_string))
}
/// `row` with its AI keys changed. Readable ones never stay.
fn with_ai_keys(row: Option<Value>, change: impl Fn(&mut AiKeys)) -> Value {
    let mut data = row.and_then(|value| value.as_object().cloned()).unwrap_or_default();
    let part = |parent: &AiKeys, name: &str| parent.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
    let mut releases = part(&data, "githubReleases");
    let mut keys = part(&releases, "aiKeys");
    keys.retain(|_, key| !key.is_string());
    change(&mut keys);
    releases.insert("aiKeys".into(), Value::Object(keys));
    releases.insert("updatedAt".into(), serde_json::json!(iso8601(now())));
    data.insert("githubReleases".into(), Value::Object(releases));
    Value::Object(data)
}
async fn change_ai_keys(app: &AppHandle, change: impl Fn(&mut AiKeys)) -> Result<(), String> {
    let state = app.state::<AccountState>();
    if state.session(app).is_none() {
        return Ok(());
    }
    let session = fresh_session(app, &state).await?;
    change_row(&session, "AI keys", |row| Ok(with_ai_keys(row, &change))).await
}
/// The keys on this PC and what is noted about them change together.
static AI_KEYS: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn ai_keys_lock() -> std::sync::MutexGuard<'static, ()> {
    AI_KEYS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
/// Saves an AI provider's key on this PC, or removes it. The account follows
/// by itself, or later if it cannot be reached now.
pub(crate) fn set_ai_key(app: &AppHandle, provider: ProviderId, key: Option<&str>) -> Result<(), String> {
    {
        let _changing = ai_keys_lock();
        match key {
            Some(key) => secrets::save_ai_key(provider, key)?,
            None => secrets::remove_ai_key(provider),
        }
        // Removed with nobody signed in: there is no account it should leave.
        let tell = key.is_some() || app.state::<AccountState>().session(app).is_some();
        note_ai_keys(|ai| if tell { ai.note_key(provider, key.is_some()) } else { ai.key_settled(provider) });
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move { settle_ai_keys(&app).await });
    Ok(())
}
fn note_ai_keys(change: impl FnOnce(&mut store::AiSettings)) {
    let noted = store::edit(|settings| {
        change(&mut settings.ai);
        Ok(())
    });
    if let Err(error) = noted {
        eprintln!("The AI keys waiting for the account could not be noted: {error}");
    }
}
/// Takes in the keys of the user's row that this PC does not have, and did not
/// have removed. A sealed one needs the vault it was sealed with, open.
fn take_ai_keys(app: &AppHandle, data: &Value) {
    let _taking = ai_keys_lock();
    let passwords = app.state::<crate::passwords::PasswordsState>();
    let removed = store::load().map(|settings| settings.ai.keys_leaving).unwrap_or_default();
    for (name, value) in ai_keys_of(data).into_iter().flatten() {
        let Some(provider) = ProviderId::from_str(name)
            .filter(|provider| !removed.contains(provider) && secrets::ai_key(*provider).is_none())
        else {
            continue;
        };
        if let Some(key) = opened_ai_key(&passwords, provider, value) {
            let _ = secrets::save_ai_key(provider, &key);
        }
    }
}
/// The key itself, out of what the account has for `provider`.
fn opened_ai_key(
    passwords: &crate::passwords::PasswordsState,
    provider: ProviderId,
    value: &Value,
) -> Option<zeroize::Zeroizing<String>> {
    let text = |field: &str| value.get(field).and_then(Value::as_str);
    let key = match (value.as_str(), text("vault").zip(text("sealed"))) {
        (Some(readable), _) => zeroize::Zeroizing::new(readable.to_string()),
        (None, Some((vault, sealed))) => {
            let key = passwords.open_secret(&ai_key_name(provider), vault, sealed)?;
            zeroize::Zeroizing::new(std::str::from_utf8(&key).ok()?.to_string())
        }
        (None, None) => return None,
    };
    // Only something shaped like a key, as when it is typed in.
    secrets::check_secret(&key, "key").ok().map(zeroize::Zeroizing::new)
}
/// The providers whose keys the account should get, sealed: those that are
/// waiting to go up, and those it still has readable.
fn ai_keys_going_up(
    data: &Value,
    waiting: &[ProviderId],
) -> Vec<ProviderId> {
    let mut going_up = waiting.to_vec();
    for (name, key) in ai_keys_of(data).into_iter().flatten() {
        if let Some(provider) = ProviderId::from_str(name)
            && key.is_string()
            && !going_up.contains(&provider)
        {
            going_up.push(provider);
        }
    }
    going_up
}
/// Brings this PC and the account together: keys missing here come from
/// there, those waiting to go up or kept readable before go up sealed, and
/// those removed here leave it. Readable ones leave the account whether the
/// vault is open or not. Also when the vault opens.
pub(crate) async fn settle_ai_keys(app: &AppHandle) {
    let state = app.state::<AccountState>();
    if state.session(app).is_none() {
        return;
    }
    let Ok(session) = fresh_session(app, &state).await else { return };
    let Ok(data) = read_row(&session).await.map(Option::unwrap_or_default) else { return };
    take_ai_keys(app, &data);
    let readable = has_readable_ai_keys(&data);
    let (going_up, removed, keys) = {
        let _reading = ai_keys_lock();
        let noted = store::load().map(|settings| settings.ai).unwrap_or_default();
        let going_up = ai_keys_going_up(&data, &noted.keys_going_up);
        let keys: Vec<_> = going_up.iter().filter_map(|provider| Some((*provider, secrets::ai_key(*provider)?))).collect();
        (going_up, noted.keys_leaving, keys)
    };
    let sealed: Vec<_> = keys.iter().filter_map(|(provider, key)| Some((*provider, key, sealed_ai_key(app, *provider, key)?))).collect();
    if sealed.is_empty() && !readable && removed.is_empty() {
        return;
    }
    let sent = change_ai_keys(app, |keys| {
        for provider in &removed {
            keys.remove(provider.as_str());
        }
        for (provider, _, sealed) in &sealed {
            keys.insert(provider.as_str().to_string(), sealed.clone());
        }
    })
    .await;
    if sent.is_err() {
        return;
    }
    let _noting = ai_keys_lock();
    note_ai_keys(|ai| {
        for provider in going_up {
            // Not sent, or changed meanwhile: it still has to go. Also one the account had readable, which has left it.
            let as_sent = sealed.iter().any(|(sent, key, _)| *sent == provider && secrets::ai_key(provider).as_ref() == Some(*key));
            if as_sent { ai.key_settled(provider) } else if secrets::ai_key(provider).is_some() { ai.note_key(provider, true) }
        }
        for provider in removed.iter().filter(|provider| secrets::ai_key(**provider).is_none()) {
            ai.key_settled(*provider);
        }
    });
}
// --------------------------------------------------------------------------- Sign-in
fn verify_picture_account(
    expected: &str,
    current: Option<&Profile>,
    renewed: &Profile,
) -> Result<(), &'static str> {
    if current.is_some_and(|profile| profile.id == expected && profile.provider == renewed.provider) && renewed.id == expected {
        Ok(())
    } else {
        Err("Choose the account already connected to MYLE.")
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
        &format!("{}/rest/v1/{TABLE}", base()),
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
    fn a_readable_ai_key_never_stays_in_the_account() {
        let row = serde_json::json!({
            "gameSaves": { "backupPath": "D:/Saves" },
            "githubReleases": {
                "repos": ["one"],
                "aiKeys": { "groq": "gsk_readable", "gemini": { "vault": "v", "sealed": "x" } }
            }
        });
        assert!(has_readable_ai_keys(&row));
        let after = with_ai_keys(Some(row), |_| {});
        assert!(!has_readable_ai_keys(&after) && !after.to_string().contains("gsk_readable"));
        assert_eq!(after["githubReleases"]["aiKeys"], serde_json::json!({ "gemini": { "vault": "v", "sealed": "x" } }));
        assert_eq!(after["githubReleases"]["repos"], serde_json::json!(["one"]), "the rest is not touched");
        assert_eq!(after["gameSaves"]["backupPath"], "D:/Saves");
        // No row yet, or one of another shape.
        for row in [None, Some(serde_json::json!("text")), Some(serde_json::json!({ "githubReleases": 3 }))] {
            let made = with_ai_keys(row, |keys| { keys.insert("groq".into(), serde_json::json!({ "vault": "v", "sealed": "y" })); });
            assert_eq!(made["githubReleases"]["aiKeys"]["groq"]["sealed"], "y");
        }
    }

    #[test]
    fn an_ai_key_opens_only_with_the_vault_that_sealed_it() {
        let folder = crate::test_dirs::temp_dir("ai-key");
        let passwords = crate::passwords::PasswordsState::for_tests(&folder);
        let (vault, sealed) = passwords.seal_secret(&ai_key_name(ProviderId::Groq), b"gsk_0123456789").unwrap();
        let kept = serde_json::json!({ "vault": vault, "sealed": sealed });
        assert_eq!(opened_ai_key(&passwords, ProviderId::Groq, &kept).unwrap().as_str(), "gsk_0123456789");
        assert!(opened_ai_key(&passwords, ProviderId::Gemini, &kept).is_none(), "sealed for another provider");
        let elsewhere = serde_json::json!({ "vault": "another", "sealed": sealed });
        assert!(opened_ai_key(&passwords, ProviderId::Groq, &elsewhere).is_none());
        // As the account kept them before: taken in once more, if it is a key.
        assert_eq!(opened_ai_key(&passwords, ProviderId::Groq, &serde_json::json!("gsk_readable")).unwrap().as_str(), "gsk_readable");
        for odd in [serde_json::json!("short"), serde_json::json!("two words here"), serde_json::json!({ "vault": "v" }), serde_json::json!(4)] {
            assert!(opened_ai_key(&passwords, ProviderId::Groq, &odd).is_none(), "{odd}");
        }
    }

    #[test]
    fn keys_saved_behind_a_locked_vault_and_readable_ones_go_up() {
        let row = serde_json::json!({ "githubReleases": { "aiKeys": {
            "groq": "gsk_readable", "gemini": { "vault": "v", "sealed": "x" }, "unknown": "key-of-another-app"
        } } });
        assert_eq!(ai_keys_going_up(&row, &[]), [ProviderId::Groq]);
        assert_eq!(ai_keys_going_up(&row, &[ProviderId::DeepSeek, ProviderId::Groq]), [ProviderId::DeepSeek, ProviderId::Groq]);
        assert!(ai_keys_going_up(&serde_json::json!({}), &[]).is_empty());
    }

    #[test]
    fn picture_refresh_only_updates_the_active_account() {
        let original = Profile {
            id: "first".into(),
            name: None,
            email: None,
            avatar_url: None,
            other_pictures: Vec::new(),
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
