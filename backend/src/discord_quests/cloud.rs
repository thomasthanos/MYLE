//! This page with the user's MYLE account, for a new PC or a reinstalled one.
//!
//! The switches (Auto-Pilot among them) go as they are: the newest change
//! wins. The token is different: whoever has it has the whole Discord
//! account. It leaves this PC only sealed with the key of the user's own
//! MYLE Passwords vault, which is never sent anywhere, so neither the account
//! server nor anyone who reads its database can use it. Without a vault it
//! stays on this PC alone.
//!
//! Both sit in the account's private row, next to the app's other settings.
use super::models::{DbSettings, LogLevel, TokenBackup};
use super::{client::DiscordApi, settings, state_of};
use crate::passwords::PasswordsState;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use zeroize::Zeroizing;

/// This page's part of the account's row.
pub(crate) const SECTION: &str = "discordQuests";
const FILE: &str = "account.json";
/// What the sealed token is sealed for; another secret's seal never fits.
const SEAL_NAME: &str = "discord-quests-token";

/// What this PC knows about the account's copy. No token, and nothing that
/// gives one away.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Known {
    /// When the switches last changed here, in milliseconds since 1970; 0 when
    /// that was before they were synced.
    changed_at: u64,
    /// The token, account and vault the account's copy was made from (`mark`).
    token_mark: Option<String>,
    /// The token was forgotten here, and its copy in the account still has to go.
    forget_pending: bool,
    /// The user disconnected on this PC: the account's copy, which another PC may
    /// make again, is not brought back here by itself.
    disconnected: bool,
    /// The refused token the user was already told about (`mark`).
    told_refused: Option<String>,
}

fn load(folder: &Path) -> Known {
    std::fs::read(folder.join(FILE)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn store(folder: &Path, known: &Known) {
    if let Ok(bytes) = serde_json::to_vec(known) {
        let _ = crate::game_saves::atomic::write(&folder.join(FILE), &bytes);
    }
}

fn update(change: impl FnOnce(&mut Known)) {
    if let Ok(folder) = settings::folder() {
        let mut known = load(&folder);
        change(&mut known);
        store(&folder, &known);
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_millis() as u64).unwrap_or(0)
}

/// Names a copy without giving the token away.
fn mark(user: &str, vault: &str, token: &str) -> String {
    let mut hash = Sha256::new();
    for part in ["myle-discord-quests", user, vault, token] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What to do about the switches, given what the account has.
#[derive(Debug, PartialEq)]
enum Step {
    Take(DbSettings, u64),
    Send,
    Nothing,
}

/// `changed_at` is 0 for switches from before they were synced, and `None` when
/// this PC has never saved any: then there is nothing to send.
fn compare(section: Option<&Value>, here: &DbSettings, changed_at: Option<u64>) -> Step {
    let there = section.and_then(|section| {
        let settings: DbSettings = serde_json::from_value(section.get("settings")?.clone()).ok()?;
        Some((settings.sane(), section.get("changedAt")?.as_u64()?))
    });
    match (there, changed_at) {
        (None, None) => Step::Nothing,
        (None, Some(_)) => Step::Send,
        (Some((settings, at)), known) if at > known.unwrap_or(0) => {
            if settings == *here { Step::Nothing } else { Step::Take(settings, at) }
        }
        (Some((_, at)), Some(known)) if at < known => Step::Send,
        (Some(_), _) => Step::Nothing,
    }
}

fn with_settings(section: Option<Value>, settings: &DbSettings, changed_at: u64) -> Value {
    let mut section = object(section);
    section.insert("settings".into(), json!(settings));
    section.insert("changedAt".into(), json!(changed_at));
    Value::Object(section)
}

fn with_token(section: Option<Value>, token: Option<(&str, &str)>) -> Value {
    let mut section = object(section);
    match token {
        Some((vault, sealed)) => section.insert("token".into(), json!({ "vault": vault, "sealed": sealed })),
        None => section.remove("token"),
    };
    Value::Object(section)
}

fn object(value: Option<Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(object)) => object,
        _ => Map::new(),
    }
}

/// The switches changed on this PC.
pub(super) fn settings_changed(app: &AppHandle) {
    update(|known| known.changed_at = now_ms());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = send_settings(&app).await;
    });
}

async fn send_settings(app: &AppHandle) -> Result<(), String> {
    let at = match settings::folder().map(|folder| load(&folder).changed_at)? {
        0 => {
            let at = now_ms();
            update(|known| known.changed_at = at);
            at
        }
        at => at,
    };
    let settings = super::settings();
    crate::account::change_section(app, SECTION, move |section| with_settings(section, &settings, at)).await
}

/// The account's row was read: after a sign-in, at the start, on "Sync now".
pub(crate) fn pulled(app: &AppHandle, row: Option<&Value>) {
    let section = row.and_then(|row| row.get(SECTION)).cloned();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(folder) = settings::folder() else { return };
        let changed_at = settings::are_saved(&folder).then(|| load(&folder).changed_at);
        match compare(section.as_ref(), &super::settings(), changed_at) {
            Step::Take(new, at) => take_settings(&app, &new, at),
            Step::Send => drop(send_settings(&app).await),
            Step::Nothing => {}
        }
        match_token(&app, section).await;
    });
}

fn take_settings(app: &AppHandle, new: &DbSettings, at: u64) {
    let state = state_of(app);
    {
        let _settings = state.lock_settings();
        if super::save_settings(new).is_err() {
            return;
        }
        update(|known| known.changed_at = at);
        state.with_session(|session| session.set_auto_pilot(new.auto_pilot));
    }
    state.emit_status(app);
    super::start_pilot(app);
}

/// The vault was opened: a copy waiting for it can be made, or read.
pub(crate) fn vault_opened(app: &AppHandle) {
    if crate::account::user_id(app).is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(section) = crate::account::section(&app, SECTION).await else { return };
        match_token(&app, section).await;
    });
}

/// Makes the account's copy of this PC's token, or brings the account's here
/// when this PC has none that works.
async fn match_token(app: &AppHandle, section: Option<Value>) {
    let Some(user) = crate::account::user_id(app) else { return };
    let passwords = app.state::<PasswordsState>().inner().clone();
    let state = state_of(app);
    let Ok(folder) = settings::folder() else { return };
    let known = load(&folder);
    if known.forget_pending {
        remove_copy(app).await;
    }
    if settings::token().is_some() && !state.is_refused() {
        let _ = send_token(app).await;
        return;
    }
    if known.disconnected || known.forget_pending {
        return;
    }
    let copy = section.as_ref().and_then(|section| section.get("token"));
    let field = |name: &str| copy.and_then(|copy| copy.get(name)).and_then(Value::as_str);
    let (Some(vault), Some(sealed)) = (field("vault"), field("sealed")) else { return };
    let Some(token) = passwords.open_secret(SEAL_NAME, vault, sealed) else { return };
    let Some(token) = std::str::from_utf8(&token).ok().and_then(|text| settings::check_token(text).ok()).map(Zeroizing::new) else {
        return;
    };
    // The same one Discord has already refused here.
    if settings::token().is_some_and(|known| *known == *token) {
        return;
    }
    let Ok(api) = DiscordApi::new(token.clone()) else { return };
    let _credentials = state.lock_credentials().await;
    let Ok(account) = api.account().await else { return };
    if settings::save_token(&token).is_err() {
        return;
    }
    update(|known| known.token_mark = Some(mark(&user, vault, &token)));
    state.set_refused(false);
    state.log(app, LogLevel::Info, format!("Connected as @{} with the copy in your MYLE account.", account.username));
    state.remember_account(Some(account));
    state.emit_status(app);
    super::start_pilot(app);
}

/// Seals this PC's token for the account, unless the copy there is this one.
pub(super) async fn send_token(app: &AppHandle) -> Result<(), String> {
    let (Some(user), Some(token)) = (crate::account::user_id(app), settings::token()) else { return Ok(()) };
    let Some((vault, sealed)) = app.state::<PasswordsState>().seal_secret(SEAL_NAME, token.as_bytes()) else {
        return Ok(()); // No vault, or a locked one: `vault_opened` comes back to it.
    };
    let copy = mark(&user, &vault, &token);
    if load(&settings::folder()?).token_mark.as_deref() == Some(&copy) {
        return Ok(());
    }
    crate::account::change_section(app, SECTION, move |section| with_token(section, Some((&vault, &sealed)))).await?;
    update(|known| {
        known.token_mark = Some(copy);
        known.forget_pending = false;
    });
    Ok(())
}

/// The user gave this PC a token.
pub(super) fn connected() {
    update(|known| known.disconnected = false);
}

/// The user forgot the token: its copy goes too, now or when the account can be reached.
pub(super) async fn token_forgotten(app: &AppHandle) {
    update(|known| {
        known.token_mark = None;
        known.forget_pending = true;
        known.disconnected = true;
    });
    remove_copy(app).await;
}

async fn remove_copy(app: &AppHandle) {
    // Signed out, the copy cannot be reached; it goes with the next sync.
    if crate::account::user_id(app).is_some()
        && crate::account::change_section(app, SECTION, |section| with_token(section, None)).await.is_ok()
    {
        update(|known| known.forget_pending = false);
    }
}

/// Whether the user still has to be told that Discord refused this PC's token:
/// once for each token, not at every start.
pub(super) fn tell_refused() -> bool {
    let (Some(token), Ok(folder)) = (settings::token(), settings::folder()) else { return false };
    let this = Some(mark("", "", &token));
    let mut known = load(&folder);
    if known.told_refused == this {
        return false;
    }
    known.told_refused = this;
    store(&folder, &known);
    true
}

/// Where a copy of the token is, for the page to say.
pub(super) fn backup(app: &AppHandle) -> TokenBackup {
    let Some(user) = crate::account::user_id(app) else { return TokenBackup::SignedOut };
    let passwords = app.state::<PasswordsState>();
    let Some(vault) = passwords.vault_id() else { return TokenBackup::NoVault };
    let saved = settings::token()
        .zip(settings::folder().ok())
        .is_some_and(|(token, folder)| load(&folder).token_mark == Some(mark(&user, &vault, &token)));
    if saved { TokenBackup::Saved } else { TokenBackup::VaultLocked }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(auto_pilot: bool) -> DbSettings {
        DbSettings { auto_pilot, ..Default::default() }
    }

    #[test]
    fn the_newest_change_of_the_switches_wins() {
        let there = with_settings(None, &settings(true), 500);
        assert_eq!(compare(Some(&there), &settings(false), Some(100)), Step::Take(settings(true), 500));
        assert_eq!(compare(Some(&there), &settings(false), Some(900)), Step::Send);
        assert_eq!(compare(Some(&there), &settings(true), Some(100)), Step::Nothing, "the same already");
        assert_eq!(compare(Some(&there), &settings(false), Some(500)), Step::Nothing, "this PC's own change");
        // A PC that never synced takes what the account has; an account that has none gets this PC's.
        assert_eq!(compare(Some(&there), &settings(false), Some(0)), Step::Take(settings(true), 500));
        assert_eq!(compare(None, &settings(true), Some(0)), Step::Send);
        assert_eq!(compare(Some(&json!({"settings": "broken"})), &settings(true), Some(0)), Step::Send);
        // Someone who never used the page: nothing is written to their account.
        assert_eq!(compare(None, &settings(false), None), Step::Nothing);
        assert_eq!(compare(Some(&there), &settings(false), None), Step::Take(settings(true), 500));
        // Whatever is in the account stays inside what the engine can do.
        let odd = json!({"settings": {"autoPilot": true, "videoIntervalSeconds": 1}, "changedAt": 5});
        assert!(matches!(compare(Some(&odd), &settings(false), Some(0)), Step::Take(new, 5) if new.video_interval_seconds == 5));
    }

    #[test]
    fn the_switches_and_the_token_do_not_disturb_each_other() {
        let section = with_token(Some(with_settings(None, &settings(true), 5)), Some(("vault", "v1.sealed")));
        assert_eq!(section["token"], json!({"vault": "vault", "sealed": "v1.sealed"}));
        let changed = with_settings(Some(section), &settings(false), 9);
        assert_eq!(changed["token"]["sealed"], "v1.sealed");
        let forgotten = with_token(Some(changed), None);
        assert!(forgotten.get("token").is_none());
        assert_eq!((&forgotten["settings"]["autoPilot"], &forgotten["changedAt"]), (&json!(false), &json!(9)));
    }

    #[test]
    fn a_mark_tells_copies_apart_and_holds_no_token() {
        let token = "MTIzNDU2Nzg5MDEyMzQ1Ng.Ga4TcD.aVeryLongSecretThatIsHereOnlyForTheTest";
        let this = mark("user", "vault", token);
        assert_eq!(this, mark("user", "vault", token));
        for other in [mark("other", "vault", token), mark("user", "new vault", token), mark("user", "vault", "another"), mark("userv", "ault", token)] {
            assert_ne!(this, other);
        }
        assert!(!this.contains("Ga4TcD") && this.len() == 64);
    }

    #[test]
    fn what_is_known_survives_a_restart_and_a_broken_file_means_nothing_is() {
        let folder = crate::test_dirs::temp_dir("discord-quests-account");
        assert_eq!(load(&folder), Known::default());
        let known = Known { changed_at: 7, token_mark: Some("a".into()), forget_pending: true, disconnected: true, told_refused: Some("b".into()) };
        store(&folder, &known);
        assert_eq!(load(&folder), known);
        std::fs::write(folder.join(FILE), "{").unwrap();
        assert_eq!(load(&folder), Known::default());
        let _ = std::fs::remove_dir_all(folder);
    }
}
