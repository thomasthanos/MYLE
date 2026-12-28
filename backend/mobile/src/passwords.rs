//! The vault's commands, with the names and answers of the Windows app's
//! (`backend/src/passwords/mod.rs`), so the same page works on both: only
//! what a phone does (no browser extension, no Windows programs, no import
//! or export) is left out.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use myle_vault::VaultCell;
use myle_vault::cell::Idle;
use myle_vault::crypto::KdfParams;
use myle_vault::vault::{DeletedInfo, EntryInput, OldPassword, Status, StatusInfo, Summary, Vault, check_master};
use myle_vault::activity::What;
use myle_vault::{generator, icons, import, strength, sync, totp, vault};
use tauri_plugin_myle_mobile::MobileExt;
use tauri::{AppHandle, Emitter, Manager, State};
use zeroize::Zeroizing;

/// Sent to the page when the vault locks itself.
const LOCKED_EVENT: &str = "passwords-locked";
/// Sent a little before that, with the seconds left; 0 when it is put off.
const LOCKING_EVENT: &str = "passwords-locking";
/// Sent when an entry changed outside the page.
const CHANGED_EVENT: &str = "passwords-changed";
/// Sent after a background sync, so an open page shows what came in.
const SYNCED_EVENT: &str = "passwords-synced";
/// What a sync has to tell the user of what they share.
const NEWS_EVENT: &str = "passwords-news";
/// How often the vault syncs by itself while the app is open.
const SYNC_EVERY: Duration = Duration::from_secs(5 * 60);
/// Away from the app this long, and the vault is locked when the user comes
/// back (unless they chose never to lock it).
const AWAY_LOCK: Duration = Duration::from_secs(60);

/// One sync at a time: a background pass and "Sync now" must not interleave.
pub(crate) static SYNCING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone)]
pub struct PasswordsState {
    pub(crate) cell: VaultCell,
    /// Since when the app has been out of sight, by the monotonic clock and by
    /// the wall clock: the monotonic one stops while the phone sleeps.
    hidden_at: Arc<Mutex<Option<(Instant, SystemTime)>>>,
}

impl PasswordsState {
    /// `dir`: the app's own folder, where the vault lives.
    pub fn new(dir: PathBuf) -> Self {
        let path = dir.join("passwords.vault");
        Self::from_cell(VaultCell::new(move || Ok(path.clone())))
    }

    pub(crate) fn from_cell(cell: VaultCell) -> Self {
        Self {
            cell,
            hidden_at: Arc::default(),
        }
    }

    pub(crate) fn with<T>(&self, f: impl FnOnce(&mut Vault) -> Result<T, String>) -> Result<T, String> {
        self.cell.with(f)
    }

    fn with_quiet<T>(&self, f: impl FnOnce(&mut Vault) -> Result<T, String>) -> Result<T, String> {
        self.cell.with_quiet(f)
    }

    /// How long a copied password stays on the clipboard.
    pub(crate) fn clipboard_time(&self) -> Duration {
        let seconds = self.with_quiet(|vault| Ok(vault.prefs().clipboard_seconds)).unwrap_or(30);
        Duration::from_secs(u64::from(seconds.clamp(5, 600)))
    }

    /// The same, off the async runtime: deriving a key takes a moment.
    pub(crate) async fn with_blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Vault) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let state = self.clone();
        tauri::async_runtime::spawn_blocking(move || state.with(f))
            .await
            .map_err(|e| e.to_string())?
    }

    fn hidden_since(&self) -> std::sync::MutexGuard<'_, Option<(Instant, SystemTime)>> {
        self.hidden_at.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn clear_local(&self) -> Result<(), String> {
        self.cell.clear_local()?;
        *self.hidden_since() = None;
        Ok(())
    }

    /// Back in sight: locks the vault if the app was away a while (and the
    /// user did not choose never to lock it). Whether it locked it.
    fn lock_now_if_away(&self) -> bool {
        let Some((left, left_wall)) = self.hidden_since().take() else { return false };
        // `Instant` counts only the time the phone was awake: a night in a
        // pocket can read as seconds. The wall clock does not stop; a wall
        // clock that went back reads as a long time away (locked).
        let away = left.elapsed().max(SystemTime::now().duration_since(left_wall).unwrap_or(AWAY_LOCK));
        if away < AWAY_LOCK {
            return false;
        }
        let mut slot = self.cell.lock();
        let Some(vault) = slot.as_mut() else { return false };
        if vault.status() != Status::Unlocked || vault.prefs().auto_lock_minutes == 0 {
            return false;
        }
        vault.lock();
        true
    }
}

async fn sync_once(app: &AppHandle, state: &PasswordsState) -> Result<sync::SyncResult, String> {
    let _one = SYNCING.lock().await;
    let cloud = crate::account::cloud(app).await?;
    let result = sync::run(cloud.clone(), &state.cell).await?;
    if let (Some(cloud), sync::SyncResult::Synced { .. }) = (&cloud, &result)
        && crate::safety::check_in(app, state, cloud).await
    {
        return Ok(sync::SyncResult::SignedOut);
    }
    if let (Some(cloud), sync::SyncResult::Synced { .. }) = (&cloud, &result) {
        // Extra, like the list of devices: the page says of each shared vault what is the matter with it, and of each file where it is.
        let mut news = myle_vault::sharing::sync(cloud, &state.cell).await.unwrap_or_default();
        news.extend(myle_vault::emergency::sync(cloud, &state.cell).await.unwrap_or_default());
        if !news.is_empty() {
            let _ = app.emit(NEWS_EVENT, news);
        }
        let _ = myle_vault::files::sync(cloud, &state.cell).await;
        crate::emergency::look(app, state, cloud).await;
    }
    Ok(result)
}

/// Locks the vault after the chosen idle time, and syncs it every few
/// minutes. A phone pauses the app in the background: both catch up when it
/// comes back.
pub fn watch(app: AppHandle, state: PasswordsState) {
    tauri::async_runtime::spawn(crate::safety::watch_leaks(app.clone(), state.clone()));
    let (sync_app, sync_state) = (app.clone(), state.clone());
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(SYNC_EVERY).await;
            if sync_state.cell.has_vault()
                && let Ok(result) = sync_once(&sync_app, &sync_state).await
            {
                let _ = sync_app.emit(SYNCED_EVENT, result);
            }
        }
    });
    tauri::async_runtime::spawn(async move {
        let mut warned = false;
        let mut wait = Duration::from_secs(10);
        loop {
            tokio::time::sleep(wait).await;
            let step = state.cell.idle(false);
            wait = match step {
                Idle::Wait(wait) => wait,
                Idle::Soon(left) => left.clamp(Duration::from_millis(500), Duration::from_secs(2)),
                Idle::Locked => Duration::from_secs(10),
            };
            let soon = matches!(step, Idle::Soon(_));
            if soon != warned {
                warned = soon;
                let left = if let Idle::Soon(left) = step { left.as_secs() } else { 0 };
                let _ = app.emit(LOCKING_EVENT, left);
            }
            if step == Idle::Locked {
                let _ = app.emit(LOCKED_EVENT, ());
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Commands

#[tauri::command(async)]
pub fn passwords_status(state: State<'_, PasswordsState>) -> Result<StatusInfo, String> {
    state.with_quiet(|vault| Ok(vault.status_info()))
}

/// The user touched the vault's page.
#[tauri::command(async)]
pub fn passwords_touch(state: State<'_, PasswordsState>) {
    state.cell.touch();
}

/// The page went out of sight (`hidden`) or came back. Back after a while
/// away, the vault is locked first; returns whether it was.
#[tauri::command(async)]
pub fn passwords_app_hidden(app: AppHandle, state: State<'_, PasswordsState>, hidden: bool) -> bool {
    if hidden {
        state.hidden_since().get_or_insert_with(|| (Instant::now(), SystemTime::now()));
        return false;
    }
    crate::clipboard::resumed(&app);
    state.lock_now_if_away()
}

/// A new vault. Returns the recovery code, shown to the user once.
#[tauri::command]
pub async fn passwords_create(state: State<'_, PasswordsState>, master: String) -> Result<String, String> {
    // Wiped from memory once used, as every master password here.
    let master = Zeroizing::new(master);
    check_master(&master)?;
    state
        .with_blocking(move |vault| Ok(vault.create(&master, KdfParams::new())?.to_string()))
        .await
}

#[tauri::command]
pub async fn passwords_unlock(app: AppHandle, state: State<'_, PasswordsState>, master: String) -> Result<(), String> {
    let master = Zeroizing::new(master);
    let result = state.with_blocking(move |vault| vault.unlock(&master)).await;
    crate::safety::opened(&app, &state, result).await
}

#[tauri::command]
pub async fn passwords_recover(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    code: String,
    master: String,
) -> Result<(), String> {
    let (code, master) = (Zeroizing::new(code), Zeroizing::new(master));
    check_master(&master)?;
    let result = state.with_blocking(move |vault| vault.recover(&code, &master, KdfParams::new())).await;
    crate::safety::opened(&app, &state, result).await
}

#[tauri::command]
pub async fn passwords_change_master(
    state: State<'_, PasswordsState>,
    current: String,
    master: String,
) -> Result<(), String> {
    let (current, master) = (Zeroizing::new(current), Zeroizing::new(master));
    check_master(&master)?;
    state
        .with_blocking(move |vault| vault.change_master(&current, &master, KdfParams::new()))
        .await
}

/// A new recovery code, for the user to write down. The one they have stays
/// in use until they say they have this one (`passwords_recovery_use`).
#[tauri::command]
pub async fn passwords_recovery_new(state: State<'_, PasswordsState>, master: String) -> Result<String, String> {
    let master = Zeroizing::new(master);
    state.with_blocking(move |vault| Ok(vault.new_recovery_code(&master)?.to_string())).await
}

#[tauri::command(async)]
pub fn passwords_recovery_use(state: State<'_, PasswordsState>) -> Result<(), String> {
    state.with(Vault::use_new_recovery_code)
}

/// Syncs now: after a change, on opening the app, and from "Sync now".
#[tauri::command]
pub async fn passwords_sync(app: AppHandle, state: State<'_, PasswordsState>) -> Result<sync::SyncResult, String> {
    sync_once(&app, &state).await
}

/// The account holds a different vault than this phone: replace this
/// phone's with it (the page asks first).
#[tauri::command]
pub async fn passwords_use_account_vault(app: AppHandle, state: State<'_, PasswordsState>) -> Result<(), String> {
    let _one = SYNCING.lock().await;
    sync::use_account_vault(crate::account::cloud(&app).await?, &state.cell).await
}

#[tauri::command(async)]
pub fn passwords_lock(state: State<'_, PasswordsState>) -> Result<(), String> {
    state.with(|vault| {
        vault.lock();
        Ok(())
    })
}

#[tauri::command(async)]
pub fn passwords_set_auto_lock(state: State<'_, PasswordsState>, minutes: u32) -> Result<(), String> {
    state.with(|vault| {
        let mut prefs = vault.prefs();
        prefs.auto_lock_minutes = minutes.min(24 * 60);
        vault.set_prefs(prefs)
    })
}

/// How long a copied password stays on the clipboard.
#[tauri::command(async)]
pub fn passwords_set_clipboard_seconds(state: State<'_, PasswordsState>, seconds: u32) -> Result<(), String> {
    state.with(|vault| {
        let mut prefs = vault.prefs();
        prefs.clipboard_seconds = seconds.clamp(5, 600);
        vault.set_prefs(prefs)
    })
}

/// Shows each website's icon in the list, or stops and forgets them all.
#[tauri::command(async)]
pub fn passwords_set_website_icons(state: State<'_, PasswordsState>, on: bool) -> Result<(), String> {
    state.with(|vault| {
        let mut prefs = vault.prefs();
        prefs.website_icons = on;
        vault.set_prefs(prefs)?;
        if !on {
            vault.forget_icons();
        }
        Ok(())
    })
}

/// The icons already known for the vault's websites, but those the page has
/// (`skip`); the missing and old ones come later as `passwords-icon`.
#[tauri::command]
pub async fn passwords_icons(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    skip: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    let (known, pending) = icons::lookup(&state.cell, skip)?;
    if let Some(pending) = pending {
        let cell = state.cell.clone();
        tauri::async_runtime::spawn(async move {
            pending
                .fetch(&cell, |fetched| {
                    let _ = app.emit(icons::ICON_EVENT, fetched);
                })
                .await;
        });
    }
    Ok(known)
}

#[tauri::command(async)]
pub fn passwords_list(state: State<'_, PasswordsState>) -> Result<Vec<Summary>, String> {
    // Read again after every sync, so it says nothing about the user.
    state.with_quiet(Vault::summaries)
}

/// What was deleted lately, here or on another device, and can be brought back.
#[tauri::command(async)]
pub fn passwords_deleted(state: State<'_, PasswordsState>) -> Result<Vec<DeletedInfo>, String> {
    state.with_quiet(Vault::deleted)
}

#[tauri::command(async)]
pub fn passwords_deleted_restore(state: State<'_, PasswordsState>, ids: Vec<String>) -> Result<usize, String> {
    state.with(|vault| vault.restore_deleted(&ids))
}

/// Deletes these for good, or all of them.
#[tauri::command(async)]
pub fn passwords_deleted_forget(state: State<'_, PasswordsState>, ids: Option<Vec<String>>) -> Result<usize, String> {
    state.with(|vault| vault.forget_deleted(ids.as_deref()))
}

/// The password itself, or the value of one of the entry's fields, for the
/// page to show while "Show" is on.
#[tauri::command(async)]
pub fn passwords_reveal(state: State<'_, PasswordsState>, id: String, field: Option<String>) -> Result<String, String> {
    state.with(|vault| {
        let field = field.as_deref().unwrap_or("password");
        let text = match field {
            "password" => vault.password(&id)?,
            "notes" => vault.notes(&id)?,
            field => vault.field(&id, field)?,
        };
        vault.note(What::Shown, &id, field, "");
        Ok(text.to_string())
    })
}

#[tauri::command(async)]
pub fn passwords_history(state: State<'_, PasswordsState>, id: String) -> Result<Vec<OldPassword>, String> {
    state.with(|vault| {
        let old = vault.history(&id)?;
        vault.note(What::Shown, &id, "history", "");
        Ok(old)
    })
}

/// Copies one of an entry's values straight from the vault.
#[tauri::command(async)]
pub fn passwords_copy(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    id: String,
    field: String,
) -> Result<(), String> {
    let text = state.with(|vault| match field.as_str() {
        "password" => Ok(vault.password(&id)?),
        "username" => Ok(Zeroizing::new(vault.username(&id)?)),
        "totp" => Ok(Zeroizing::new(vault.totp(&id)?.now().code)),
        "notes" => vault.notes(&id),
        // One of the entry's own, by its id.
        field => vault.field(&id, field),
    })?;
    crate::clipboard::copy_secret(&app, &text, state.clipboard_time())?;
    if field != "username" {
        state.with(|vault| {
            vault.note(What::Copied, &id, &field, "");
            Ok(())
        })?;
    }
    Ok(())
}

/// The QR code another phone joins the entry's Wi-Fi network with.
#[tauri::command(async)]
pub fn passwords_wifi_qr(state: State<'_, PasswordsState>, id: String) -> Result<myle_vault::qr::Drawn, String> {
    state.with(|vault| {
        let code = vault.wifi_qr(&id)?;
        vault.note(What::Shown, &id, "wifi.password", "");
        Ok(code)
    })
}

/// Copies text the page already has (a generated password), the same way.
#[tauri::command(async)]
pub fn passwords_copy_text(app: AppHandle, state: State<'_, PasswordsState>, text: String) -> Result<(), String> {
    crate::clipboard::copy_secret(&app, &Zeroizing::new(text), state.clipboard_time())
}

/// The entry's 2FA code now; the page asks again when it runs out. Showing
/// it does not keep the vault open: only the user's taps do.
#[tauri::command(async)]
pub fn passwords_totp(state: State<'_, PasswordsState>, id: String) -> Result<totp::Code, String> {
    state.with_quiet(|vault| Ok(vault.totp(&id)?.now()))
}

/// Whose key it is and how its codes are made, for the editor to show
/// before saving; never the key.
#[tauri::command(async)]
pub fn passwords_totp_check(text: String) -> Result<totp::Info, String> {
    Ok(totp::Totp::parse(&Zeroizing::new(text))?.info())
}

#[cfg(not(target_os = "android"))]
#[tauri::command(async)]
pub fn passwords_passkey_delete(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    id: String,
    credential_id: String,
) -> Result<(), String> {
    state.with(|vault| vault.delete_passkey(&id, &credential_id))?;
    let _ = app.emit(CHANGED_EVENT, ());
    Ok(())
}

#[tauri::command(async)]
pub fn passwords_save(state: State<'_, PasswordsState>, entry: EntryInput) -> Result<String, String> {
    state.with(|vault| vault.save(&entry))
}

/// "Delete all passwords": asks for the master password again, then removes
/// every password (entries with passkeys stay unless `with_passkeys`). The
/// page syncs right after, so the account and other devices follow.
#[tauri::command]
pub async fn passwords_delete_all(
    state: State<'_, PasswordsState>,
    master: String,
    with_passkeys: bool,
) -> Result<myle_vault::vault::DeleteAll, String> {
    let master = zeroize::Zeroizing::new(master);
    state
        .with_blocking(move |vault| {
            vault.verify_master(&master)?;
            vault.delete_all(with_passkeys && !cfg!(target_os = "android"))
        })
        .await
}

/// Deletes these. They can be brought back for a while (`passwords_deleted`).
#[tauri::command(async)]
pub fn passwords_delete_many(state: State<'_, PasswordsState>, ids: Vec<String>) -> Result<usize, String> {
    #[cfg(target_os = "android")]
    return state.with(|vault| delete_on_android(vault, &ids));
    #[cfg(not(target_os = "android"))]
    state.with(|vault| vault.delete_many(&ids))
}

/// Puts these logins in a folder, or in none for an empty name.
#[tauri::command(async)]
pub fn passwords_move(state: State<'_, PasswordsState>, ids: Vec<String>, folder: String) -> Result<usize, String> {
    state.with(|vault| vault.move_to_folder(&ids, &folder))
}

/// Keeps a login being written, sealed, until it is saved or thrown away
/// (`None`): the vault may lock, or the phone end the app, in the middle of it.
#[tauri::command(async)]
pub fn passwords_draft_keep(state: State<'_, PasswordsState>, draft: Option<String>) -> Result<(), String> {
    let draft = draft.map(Zeroizing::new);
    state.with_quiet(|vault| vault.keep_draft(draft.as_ref().map(|text| text.as_str())))
}

#[tauri::command(async)]
pub fn passwords_draft(state: State<'_, PasswordsState>) -> Result<Option<String>, String> {
    state.with_quiet(|vault| Ok(vault.draft()?.map(|text| text.to_string())))
}

/// The logins that share a password, one list for each such password.
#[tauri::command(async)]
pub fn passwords_shared(state: State<'_, PasswordsState>) -> Result<Vec<Vec<String>>, String> {
    state.with_quiet(Vault::shared_passwords)
}

/// Hands the recovery code the page shows to the share sheet, as a small
/// text file ("Save to Files", a printer); the app's own copy is deleted as
/// soon as the sheet closes. Whether it was shared.
#[tauri::command]
pub async fn passwords_recovery_save(app: AppHandle, code: String) -> Result<bool, String> {
    let text = vault::recovery_sheet(&Zeroizing::new(code));
    share_file(&app, "MYLE recovery code.txt", text.as_bytes()).await
}

#[cfg(any(target_os = "android", test))]
fn delete_on_android(vault: &mut Vault, ids: &[String]) -> Result<usize, String> {
    // Android does not show passkeys: a login that has one is not to go from here unseen.
    let kept = vault.summaries()?.into_iter().filter(|entry| !entry.passkeys.is_empty() && ids.contains(&entry.id));
    let kept: Vec<String> = kept.map(|entry| entry.id).collect();
    let going: Vec<String> = ids.iter().filter(|id| !kept.contains(id)).cloned().collect();
    if going.is_empty() && !kept.is_empty() {
        return Err("This login includes a passkey managed on your PC. Delete the login from MYLE on your PC.".into());
    }
    vault.delete_many(&going)
}

#[cfg(test)]
mod deletion_tests {
    use super::*;

    #[test]
    fn android_deletion_preserves_hidden_synced_passkeys() {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("myle-android-delete-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut vault = Vault::open(dir.join("passwords.vault")).unwrap();
        let mut kdf = KdfParams::new();
        kdf.memory = 256;
        kdf.iterations = 1;
        vault.create("fixture master", kdf).unwrap();
        let input: EntryInput = serde_json::from_value(serde_json::json!({
            "title": "Google", "username": "fixture@example.com", "password": "fixture password",
            "urls": ["https://accounts.google.com"], "totp": "JBSWY3DPEHPK3PXP"
        })).unwrap();
        let protected = vault.save(&input).unwrap();
        let plain = vault.save(&input).unwrap();
        vault.add_passkey(Some(&protected), myle_vault::passkeys::Passkey {
            credential_id: "fixture-credential".into(), rp_id: "google.com".into(),
            user_name: "fixture@example.com".into(), ..Default::default()
        }, "Google", "https://accounts.google.com").unwrap();
        assert!(delete_on_android(&mut vault, std::slice::from_ref(&protected)).is_err(), "Android cannot delete the passkey it does not display");
        assert_eq!(vault.password(&protected).unwrap().as_str(), "fixture password");
        assert_eq!(vault.totp(&protected).unwrap().now().code.len(), 6);
        assert_eq!(delete_on_android(&mut vault, &[plain, protected]).unwrap(), 1, "the other one goes");
        let entries = vault.summaries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].passkeys[0].credential_id, "fixture-credential");
        drop(vault);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[tauri::command(async)]
pub fn passwords_generate(options: generator::Options) -> Result<String, String> {
    Ok(generator::generate(&options)?.to_string())
}

/// How the user likes new passwords made; `None`: never said.
#[tauri::command(async)]
pub fn passwords_generator(state: State<'_, PasswordsState>) -> Result<Option<generator::Options>, String> {
    state.with_quiet(|vault| Ok(vault.prefs().generator))
}

#[tauri::command(async)]
pub fn passwords_generator_keep(state: State<'_, PasswordsState>, options: generator::Options) -> Result<(), String> {
    state.with_quiet(|vault| {
        let prefs = vault.prefs();
        if prefs.generator.as_ref() == Some(&options) {
            return Ok(());
        }
        vault.set_prefs(vault::Prefs { generator: Some(options), ..prefs })
    })
}

#[tauri::command(async)]
pub fn passwords_strength(password: String) -> strength::Strength {
    strength::strength(&Zeroizing::new(password))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coming_back_after_a_while_locks_the_vault() {
        let dir = std::env::temp_dir().join(format!("myle-passwords-away-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = PasswordsState::new(dir.clone());
        state
            .with(|vault| {
                vault.create("correct horse battery staple 9", KdfParams::new())?;
                let mut prefs = vault.prefs();
                prefs.auto_lock_minutes = 15;
                vault.set_prefs(prefs)
            })
            .unwrap();
        let unlocked = || state.with_quiet(|vault| Ok(vault.status() == Status::Unlocked)).unwrap();
        assert!(unlocked());

        // A quick look at another app keeps it open.
        *state.hidden_since() = Some((Instant::now(), SystemTime::now()));
        assert!(!state.lock_now_if_away());
        assert!(unlocked());

        // A while away locks it.
        *state.hidden_since() = Some((Instant::now() - AWAY_LOCK, SystemTime::now() - AWAY_LOCK));
        assert!(state.lock_now_if_away());
        assert!(!unlocked());

        // A night asleep in a pocket: the monotonic clock barely moved.
        state.with(|vault| vault.unlock("correct horse battery staple 9")).unwrap();
        assert!(unlocked());
        *state.hidden_since() = Some((Instant::now(), SystemTime::now() - Duration::from_secs(8 * 3600)));
        assert!(state.lock_now_if_away());
        assert!(!unlocked());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Every login as a CSV in Apple Passwords' import layout, handed to the
/// share sheet ("Save to Files", then Passwords › Import). The master
/// password is asked again first; the app's own copy is deleted as soon as
/// the sheet closes. Answers whether the user shared it.
#[tauri::command]
pub async fn passwords_export_apple(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    master: String,
) -> Result<bool, String> {
    let master = Zeroizing::new(master);
    let csv = state
        .with_blocking(move |vault| {
            vault.verify_master(&master)?;
            crate::safety::note_export(vault, "A CSV file for Apple Passwords, not encrypted");
            Ok(Zeroizing::new(import::csv(&vault.all_entries()?, import::CsvLayout::Apple)))
        })
        .await?;
    share_file(&app, "MYLE Passwords.csv", csv.as_bytes()).await
}

/// Opens the share sheet over a file made for it, and deletes that file.
pub(crate) async fn share_file(app: &AppHandle, name: &str, bytes: &[u8]) -> Result<bool, String> {
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("export");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(name);
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let shown = path.to_string_lossy().into_owned();
    let handle = app.clone();
    let shared = tauri::async_runtime::spawn_blocking(move || handle.myle_mobile().share(&shown)).await;
    let _ = std::fs::remove_file(&path);
    shared.map_err(|e| e.to_string())?
}
