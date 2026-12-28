// ! The Password Manager: an end-to-end encrypted vault (`vault.rs`, ! `crypto.rs`). The page never receives the vault key; a password reaches ! it only when the user reveals it, and copying goes through ! `clipboard.rs` without passing through the page at all.
pub mod browser;
mod browser_vault;
pub(crate) mod clipboard;
mod extension_folder;
pub mod emergency;
pub mod files;
mod hello;
pub mod icons;
mod qr;
pub mod safety;
pub mod send;
pub mod sharing;
mod session;
pub mod ssh_agent;
pub mod windows_fill;
// The vault itself, shared with MYLE Passwords for phones.
use myle_vault::activity::What;
use myle_vault::cell::Idle;
use myle_vault::{VaultCell, crypto, generator, import, kinds, passkeys, strength, sync, totp, vault};
pub use windows_fill::WindowsFillState;
pub fn start_windows_fill(app: AppHandle, target: WindowsFillState) {
    windows_fill::start(app, target);
}
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
use crate::storage;
use crypto::KdfParams;
use vault::{EntryInput, OldPassword, Status, StatusInfo, Summary, Vault, check_master};
/// Sent to the page when the vault locks itself.
const LOCKED_EVENT: &str = "passwords-locked";
/// Sent a little before that, with the seconds left; 0 when it is put off.
const LOCKING_EVENT: &str = "passwords-locking";
/// Sent when an entry changed outside the page (saved from the browser).
const CHANGED_EVENT: &str = "passwords-changed";
/// Sent after a background sync, so an open page shows what came in.
const SYNCED_EVENT: &str = "passwords-synced";
/// What a sync has to tell the user of what they share.
const NEWS_EVENT: &str = "passwords-news";
/// Asks the page for the master password, for a passkey (see `ask_master`).
const VERIFY_EVENT: &str = "passwords-verify";
const VERIFY_CANCELLED_EVENT: &str = "passwords-verify-cancelled";
/// How often the vault syncs by itself while the app runs.
const SYNC_EVERY: Duration = Duration::from_secs(5 * 60);
/// One sync at a time: a background pass and "Sync now" must not interleave.
static SYNCING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
async fn sync_once(app: &AppHandle, state: &PasswordsState) -> Result<sync::SyncResult, String> {
    let _one = SYNCING.lock().await;
    let cloud = crate::account::cloud(app).await?;
    let result = sync::run(cloud.clone(), &state.cell).await?;
    if let (Some(cloud), sync::SyncResult::Synced { .. }) = (&cloud, &result)
        && safety::check_in(app, state, cloud).await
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
        emergency::look(app, state, cloud).await;
    }
    Ok(result)
}
/// Larger than any real export; a guard against picking the wrong file. A
/// backup of MYLE's own may have files in it (`vault/src/files.rs`).
const MAX_IMPORT_BYTES: u64 = 20 * 1024 * 1024;
const MAX_BACKUP_BYTES: u64 = 450 * 1024 * 1024;
#[derive(Clone)]
pub struct PasswordsState {
    cell: VaultCell,
    /// The file picked in "Import passwords": the only one an import reads.
    picked_import: Arc<Mutex<Option<String>>>,
    /// The readable CSV saved last: the only file "Delete it now" deletes.
    plain_export: Arc<Mutex<Option<PathBuf>>>,
}
impl Default for PasswordsState {
    fn default() -> Self {
        Self {
            cell: VaultCell::new(vault_path),
            picked_import: Arc::default(),
            plain_export: Arc::default(),
        }
    }
}
impl PasswordsState {
    /// An open vault of its own in `folder`, for the tests of other pages.
    #[cfg(test)]
    pub(crate) fn for_tests(folder: &Path) -> Self {
        let file = folder.join("passwords.vault");
        let state = Self { cell: VaultCell::new(move || Ok(file.clone())), picked_import: Arc::default(), plain_export: Arc::default() };
        let mut kdf = KdfParams::new();
        (kdf.memory, kdf.iterations) = (256, 1);
        state.with_quiet(|vault| vault.create("a vault for the tests", kdf).map(drop)).unwrap();
        state
    }
    /// Runs `f` on the vault for something the user did on the vault page:
    /// the vault counts as in use and stays open longer.
    fn with<T>(&self, f: impl FnOnce(&mut Vault) -> Result<T, String>) -> Result<T, String> {
        self.cell.with(f)
    }
    /// Runs `f` on the vault, opening its file the first time. For the
    /// browser extension, the sync and other background work, which must
    /// never keep an unattended vault from locking itself.
    fn with_quiet<T>(&self, f: impl FnOnce(&mut Vault) -> Result<T, String>) -> Result<T, String> {
        self.cell.with_quiet(f)
    }
    /// How long a copied password stays on the clipboard.
    pub(crate) fn clipboard_time(&self) -> Duration {
        let seconds = self.with_quiet(|vault| Ok(vault.prefs().clipboard_seconds)).unwrap_or(30);
        Duration::from_secs(u64::from(seconds.clamp(5, 600)))
    }
    /// Which vault this PC has, for the page that seals something with it.
    // Used by Discord Quests (shelved/discord-quests), kept for when it returns.
    #[allow(dead_code)]
    pub(crate) fn vault_id(&self) -> Option<String> {
        self.with_quiet(|vault| Ok(vault.vault_id())).ok().flatten()
    }
    /// Seals something of another page with the open vault's key, so only this
    /// user can read it wherever it is kept: the vault's id, and the sealed
    /// text. `None` when there is no vault, or it is locked.
    pub(crate) fn seal_secret(&self, name: &str, plain: &[u8]) -> Option<(String, String)> {
        self.with_quiet(|vault| {
            let id = vault.vault_id().ok_or("There is no vault yet.")?;
            let key = vault.key_copy()?;
            let sealed = crypto::seal(&key, &secret_aad(name, &id), plain)?;
            Ok((id, sealed))
        })
        .ok()
    }
    /// What `seal_secret` sealed with this very vault, while it is open.
    pub(crate) fn open_secret(&self, name: &str, vault_id: &str, sealed: &str) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        self.with_quiet(|vault| {
            if vault.vault_id().as_deref() != Some(vault_id) {
                return Err("It belongs to another vault.".into());
            }
            let key = vault.key_copy()?;
            crypto::open(&key, &secret_aad(name, vault_id), sealed)
        })
        .ok()
    }
    /// The same, off the async runtime: deriving a key takes a moment.
    async fn with_blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Vault) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let state = self.clone();
        tauri::async_runtime::spawn_blocking(move || state.with(f))
            .await
            .map_err(|e| e.to_string())?
    }
}
/// Ties a sealed text to what it is and to its vault.
fn secret_aad(name: &str, vault_id: &str) -> String {
    format!("myle-secret|{name}|{vault_id}")
}
fn vault_path() -> Result<PathBuf, String> {
    Ok(storage::passwords_dir()?.join("passwords.vault"))
}
/// Locks the vault after the chosen idle time and whenever Windows locks,
/// and syncs it every few minutes.
pub fn watch(app: AppHandle, state: PasswordsState) {
    let (sync_app, sync_state) = (app.clone(), state.clone());
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(SYNC_EVERY).await;
            let exists = storage::has_passwords_vault().unwrap_or(false);
            if exists && let Ok(result) = sync_once(&sync_app, &sync_state).await {
                let _ = sync_app.emit(SYNCED_EVENT, result);
            }
        }
    });
    tauri::async_runtime::spawn(safety::watch_leaks(app.clone(), state.clone()));
    // At once, not at the next look: nothing should be open on a locked PC.
    let leaving = app.clone();
    session::on_leaving(move || lock_now(&leaving));
    tauri::async_runtime::spawn(async move {
        let mut last_look = SystemTime::now();
        let mut warned = false;
        let mut wait = Duration::from_secs(10);
        let mut woke = false;
        loop {
            tokio::time::sleep(wait).await;
            // Far longer than it asked for: the PC slept, and did not say so beforehand.
            let now = SystemTime::now();
            woke |= now.duration_since(last_look).is_ok_and(|gap| gap > wait + Duration::from_secs(50));
            last_look = now;
            let step = state.cell.idle(woke);
            wait = match step {
                Idle::Wait(wait) => wait,
                Idle::Soon(left) => left.clamp(Duration::from_millis(500), Duration::from_secs(2)),
                Idle::Locked => Duration::from_secs(10),
            };
            // Kept while the vault was busy (an unlock or a save).
            woke &= matches!(step, Idle::Wait(wait) if wait < Duration::from_secs(2));
            let soon = matches!(step, Idle::Soon(_));
            if soon != warned {
                warned = soon;
                let left = if let Idle::Soon(left) = step { left.as_secs() } else { 0 };
                let _ = app.emit(LOCKING_EVENT, left);
            }
            if step == Idle::Locked {
                // A password copied before it locked does not outlive the vault.
                clipboard::clear_pending();
                let _ = app.emit(LOCKED_EVENT, ());
            }
        }
    });
}
/// Locks the vault now (the tray's "Lock the vault", a locked or sleeping
/// PC), and tells the page.
pub fn lock_now(app: &AppHandle) {
    use tauri::Manager;
    let state = app.state::<PasswordsState>();
    let was_open = state.cell.lock().as_mut().is_some_and(|vault| {
        let open = vault.status() == Status::Unlocked;
        vault.lock();
        open
    });
    clipboard::clear_pending();
    if was_open {
        let _ = app.emit(LOCKED_EVENT, ());
    }
}
/// The user moved the mouse or pressed a key on the vault's page.
#[tauri::command(async)]
pub fn passwords_touch(state: State<'_, PasswordsState>) {
    state.cell.touch();
}
#[tauri::command(async)]
pub fn passwords_status(state: State<'_, PasswordsState>) -> Result<StatusInfo, String> {
    state.with_quiet(|vault| Ok(vault.status_info()))
}
/// A new vault. Returns the recovery code, shown to the user once.
#[tauri::command]
pub async fn passwords_create(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    master: String,
) -> Result<String, String> {
    // Wiped from memory once used, as every master password here.
    let master = zeroize::Zeroizing::new(master);
    check_master(&master)?;
    let code = state
        .with_blocking(move |vault| {
            let code = vault.create(&master, KdfParams::new())?;
            Ok(code.to_string())
        })
        .await?;
    vault_opened(&app, &state);
    Ok(code)
}
#[tauri::command]
pub async fn passwords_unlock(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    master: String,
) -> Result<(), String> {
    let master = zeroize::Zeroizing::new(master);
    let result = state.with_blocking(move |vault| vault.unlock(&master)).await;
    safety::opened(&app, &state, result).await
}
#[tauri::command]
pub async fn passwords_recover(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    code: String,
    master: String,
) -> Result<(), String> {
    let (code, master) = (zeroize::Zeroizing::new(code), zeroize::Zeroizing::new(master));
    check_master(&master)?;
    let result = state.with_blocking(move |vault| vault.recover(&code, &master, KdfParams::new())).await;
    safety::opened(&app, &state, result).await
}
#[tauri::command]
pub async fn passwords_change_master(
    state: State<'_, PasswordsState>,
    current: String,
    master: String,
) -> Result<(), String> {
    let (current, master) = (zeroize::Zeroizing::new(current), zeroize::Zeroizing::new(master));
    check_master(&master)?;
    state
        .with_blocking(move |vault| vault.change_master(&current, &master, KdfParams::new()))
        .await
}
/// A new recovery code, for the user to write down. The one they have stays
/// in use until they say they have this one (`passwords_recovery_use`).
#[tauri::command]
pub async fn passwords_recovery_new(state: State<'_, PasswordsState>, master: String) -> Result<String, String> {
    let master = zeroize::Zeroizing::new(master);
    state.with_blocking(move |vault| Ok(vault.new_recovery_code(&master)?.to_string())).await
}
#[tauri::command(async)]
pub fn passwords_recovery_use(state: State<'_, PasswordsState>) -> Result<(), String> {
    state.with(Vault::use_new_recovery_code)
}
/// Syncs now: after a change, on opening the page, and from "Sync now".
#[tauri::command]
pub async fn passwords_sync(app: AppHandle, state: State<'_, PasswordsState>) -> Result<sync::SyncResult, String> {
    sync_once(&app, &state).await
}
/// The account holds a different vault than this PC: replace this PC's with
/// it (the page asks first and suggests a backup).
#[tauri::command]
pub async fn passwords_use_account_vault(app: AppHandle, state: State<'_, PasswordsState>) -> Result<(), String> {
    let _one = SYNCING.lock().await;
    sync::use_account_vault(crate::account::cloud(&app).await?, &state.cell).await
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloStatus {
    /// Windows Hello is set up on this PC.
    available: bool,
    /// It opens this vault here.
    enabled: bool,
}
#[tauri::command]
pub async fn passwords_hello_status(state: State<'_, PasswordsState>) -> Result<HelloStatus, String> {
    let vault_id = state.with_quiet(|vault| Ok(vault.vault_id()))?;
    tauri::async_runtime::spawn_blocking(move || HelloStatus {
        available: hello::available(),
        enabled: vault_id.is_some_and(|id| hello::enabled(&id)),
    })
    .await
    .map_err(|e| e.to_string())
}
/// Turns Windows Hello on (the vault must be open). The prompts run
/// without holding the vault, so the rest of the app keeps answering.
#[tauri::command]
pub async fn passwords_hello_enable(state: State<'_, PasswordsState>) -> Result<(), String> {
    let (key, vault_id) = state.with(|vault| {
        let id = vault.vault_id().ok_or("There is no vault yet.")?;
        Ok((vault.key_copy()?, id))
    })?;
    tauri::async_runtime::spawn_blocking(move || hello::enable(&key, &vault_id))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn passwords_hello_disable() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(hello::disable)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn passwords_hello_unlock(app: AppHandle, state: State<'_, PasswordsState>) -> Result<(), String> {
    let vault_id = state
        .with(|vault| Ok(vault.vault_id()))?
        .ok_or("There is no vault yet.")?;
    let key = tauri::async_runtime::spawn_blocking(move || hello::unlock(&vault_id))
        .await
        .map_err(|e| e.to_string())??;
    let result = state.with(|vault| vault.unlock_with_key(key));
    safety::opened(&app, &state, result).await
}
#[tauri::command(async)]
pub fn passwords_lock(state: State<'_, PasswordsState>) -> Result<(), String> {
    clipboard::clear_pending();
    state.with(|vault| {
        vault.lock();
        Ok(())
    })
}
#[tauri::command(async)]
pub fn passwords_set_auto_lock(
    state: State<'_, PasswordsState>,
    minutes: u32,
) -> Result<(), String> {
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
/// How long after the last backup the page suggests a new one (days; 0 never).
#[tauri::command(async)]
pub fn passwords_set_backup_reminder(state: State<'_, PasswordsState>, days: u32) -> Result<(), String> {
    state.with(|vault| {
        let mut prefs = vault.prefs();
        prefs.backup_reminder_days = days.min(3650);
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
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSetup {
    enabled: bool,
    /// The extension's folder, for "Load unpacked".
    extension_dir: Option<String>,
    /// Why a browser would not find MYLE, if one would not.
    registration_error: Option<String>,
    /// The browser whose extension asked last, and when.
    last_contact: Option<browser::Contact>,
    /// Supported browsers installed on this PC, each with its own last contact.
    installed_browsers: Vec<browser::InstalledBrowser>,
    /// The last start of the host it turned away (another browser, say).
    last_refusal: Option<browser::Refusal>,
    vault: Status,
    /// Seconds since 1970, to tell how long ago those were.
    now: u64,
    /// The version this app carries.
    bundled_version: Option<String>,
    /// The app's end of the bridge: waiting for the browsers, what went
    /// wrong last, and when a browser was last answered (Unix ms).
    server_listening: bool,
    server_error: Option<String>,
    last_served_at: Option<u64>,
    /// MYLE runs as administrator: the browsers cannot reach it.
    elevated: bool,
}
/// The `version` of an extension folder's manifest.
fn manifest_version(dir: &Path) -> Option<String> {
    let text = std::fs::read(dir.join("manifest.json")).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&text).ok()?;
    value.get("version")?.as_str().map(str::to_string)
}
/// The version of the extension in the folder browsers load it from, for the
/// copy running from there: older, it loads itself again.
pub(super) fn folder_extension_version(app: &AppHandle) -> Option<String> {
    static KNOWN: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    // MYLE brings the folder up to date as it starts, and never after.
    KNOWN
        .get_or_init(|| {
            let local = local_extension_dir().filter(|dir| dir.join("manifest.json").is_file());
            manifest_version(&local.or_else(|| extension_dir(app))?)
        })
        .clone()
}
/// `a < b` for dotted versions (1.5.0 < 1.5.1 < 1.10.0).
fn older(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a) < parts(b)
}
/// The copy of the extension for "Load unpacked": a folder of its own that
/// MYLE keeps current, so an update never moves it.
fn local_extension_dir() -> Option<PathBuf> {
    crate::storage::local_dir().ok().map(|dir| dir.join("extension"))
}
/// Copies the bundled extension over the folder copy (files written in
/// place; nothing else there is touched, so the browser keeps its id).
fn sync_local_extension(app: &AppHandle) -> Result<PathBuf, String> {
    let from = extension_dir(app).ok_or("The extension's folder was not found.")?;
    let to = local_extension_dir().ok_or("No app data folder.")?;
    if from == to {
        return Ok(to);
    }
    extension_folder::copy_tree(&from, &to).map_err(|e| format!("Could not update the extension folder: {e}"))?;
    crate::storage::hide(&to);
    Ok(to)
}
/// Check both builds, including the Firefox folder missing from older installs.
fn local_extension_outdated(local: &Path, bundled: &Path) -> bool {
    ["", "firefox"].iter().any(|folder| {
        let Some(ours) = manifest_version(&bundled.join(folder)) else { return false };
        manifest_version(&local.join(folder)).is_none_or(|have| older(&have, &ours))
    })
}
/// At start: a folder copy older than the bundled extension is brought up
/// to date (the app was updated), so reloading the extension picks it up.
pub fn refresh_local_extension(app: &AppHandle) {
    let (Some(local), Some(bundled)) = (local_extension_dir(), extension_dir(app)) else { return };
    if local.is_dir() && local_extension_outdated(&local, &bundled) {
        let _ = sync_local_extension(app);
    }
}
/// Opens the extension's page of a browser's own store in that browser.
#[tauri::command(async)]
pub fn passwords_browser_open_store(browser: String, url: String) -> Result<(), String> {
    browser::open_store(&browser, &url)
}
fn extension_dir(app: &AppHandle) -> Option<PathBuf> {
    use tauri::Manager;
    let clean = |dir: PathBuf| {
        let text = dir.to_string_lossy();
        match text.strip_prefix(r"\\?\") {
            Some(stripped) => PathBuf::from(stripped),
            None => dir,
        }
    };
    let dir = app.path().resource_dir().ok()?.join("extension");
    if dir.join("manifest.json").is_file() {
        return Some(clean(dir));
    }
    // A dev build runs from backend/target: the source folder.
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("extension");
    source
        .join("manifest.json")
        .is_file()
        .then(|| clean(source.canonicalize().unwrap_or(source)))
}
#[tauri::command(async)]
pub fn passwords_browser_get(app: AppHandle, state: State<'_, PasswordsState>) -> Result<BrowserSetup, String> {
    let (enabled, status) = state.with_quiet(|vault| Ok((vault.prefs().browser_filling, vault.status())))?;
    // Mends a missing or stale registration (the program moved, a manifest was deleted) and says what is still wrong.
    let registration_error = if enabled { browser::ensure_registered().err() } else { None };
    let bundled_version = extension_dir(&app).and_then(|d| manifest_version(&d));
    let local = local_extension_dir().filter(|d| d.join("manifest.json").is_file());
    let contacts = browser::contacts();
    let health = browser::server_health();
    Ok(BrowserSetup {
        enabled,
        extension_dir: local
            .or_else(|| extension_dir(&app))
            .map(|d| d.to_string_lossy().into_owned()),
        bundled_version,
        registration_error,
        installed_browsers: browser::installed_browsers(&contacts),
        last_contact: contacts.into_iter().next(),
        last_refusal: browser::last_refusal(),
        vault: status,
        now: vault::now(),
        server_listening: health.listening,
        server_error: health.error,
        last_served_at: health.last_served_at,
        elevated: windows_fill::this_app_elevated(),
    })
}
/// Points the browsers at this program again (their host registration and
/// the `myle:` link), without changing any setting: the "Repair" of Browser
/// filling.
#[tauri::command(async)]
pub fn passwords_browser_repair(state: State<'_, PasswordsState>) -> Result<(), String> {
    let enabled = state.with_quiet(|vault| Ok(vault.prefs().browser_filling))?;
    if !enabled {
        return Err("Browser filling is off: turn it on first.".into());
    }
    browser::register_hosts()?;
    browser::register_protocol()
}
/// Browser filling on or off: registers the native messaging host with the
/// browsers, or removes it.
#[tauri::command(async)]
pub fn passwords_browser_set(state: State<'_, PasswordsState>, enabled: bool) -> Result<(), String> {
    let was = state.with_quiet(|vault| Ok(vault.prefs().browser_filling)).unwrap_or(false);
    if enabled {
        browser::register_hosts()?;
    }
    let saved = state.with(|vault| {
        let mut prefs = vault.prefs();
        prefs.browser_filling = enabled;
        vault.set_prefs(prefs)
    });
    // Taken back only when filling was off before: a save that failed never disconnects browsers that were working.
    if saved.is_err() && enabled && !was {
        browser::unregister_hosts();
    }
    saved?;
    if !enabled {
        browser::unregister_hosts();
    }
    Ok(())
}
/// Shows the extension's folder in File Explorer, for "Load unpacked".
#[tauri::command(async)]
pub fn passwords_open_extension_dir(app: AppHandle) -> Result<(), String> {
    // The folder copy, made or brought up to date first.
    let dir = sync_local_extension(&app).or_else(|_| extension_dir(&app).ok_or("The extension's folder was not found."))?;
    std::process::Command::new(crate::apps::process::explorer())
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
/// Starts answering the browser extension, and keeps the browsers pointed
/// at this program while filling is on.
pub fn serve_browser(app: AppHandle, state: PasswordsState) {
    tauri::async_runtime::spawn_blocking(move || {
        if storage::has_passwords_vault().unwrap_or(false) {
            ssh_agent::start_if_on(&app, &state);
        }
        // A new installation still answers explicit browser requests, without
        // instantiating a vault or changing any existing browser registrations.
        let enabled = match storage::has_passwords_vault() {
            Ok(true) => {
                let _ = state.with_quiet(|vault| vault.apply_filling_default());
                state.with_quiet(|vault| Ok(vault.prefs().browser_filling))
            }
            Ok(false) => Err("No local vault".into()),
            Err(error) => Err(error),
        };
        browser::serve(app, state, enabled);
    });
}
/// After an unlock: makes sure the browsers can still reach this program
/// (a manifest deleted meanwhile, say), off the caller's thread.
/// The vault was just opened: what waited for it goes on.
fn vault_opened(app: &AppHandle, state: &PasswordsState) {
    mend_browser_registration(state);
    let _ = app.emit("myle-feature-readiness", ());
    let (app, state) = (app.clone(), state.clone());
    tauri::async_runtime::spawn(async move {
        crate::account::settle_ai_keys(&app).await;
        safety::look_if_due(&app, &state).await;
    });
}
fn mend_browser_registration(state: &PasswordsState) {
    if state.with_quiet(|vault| Ok(vault.prefs().browser_filling)).unwrap_or(false) {
        std::thread::spawn(|| {
            let _ = browser::ensure_registered();
            let _ = browser::register_protocol();
        });
    }
}
/// A site that insists on user verification for a passkey, on a PC without
/// Windows Hello: the master password, typed in MYLE, stands in.
struct Verifying {
    id: u64,
    site: String,
    /// It is for a guarded entry of this name, not for a site's passkey.
    what: Confirming,
    reply: tokio::sync::oneshot::Sender<bool>,
}
static VERIFYING: Mutex<Option<Verifying>> = Mutex::new(None);
static NEXT_VERIFY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
const VERIFY_WAIT: Duration = Duration::from_secs(120);
/// Dropping a timed-out or cancelled browser wait clears only its own
/// verification cell and modal; a newer site's prompt remains untouched.
struct VerificationGuard<'a> {
    id: u64,
    app: &'a AppHandle,
}
fn take_verification(slot: &mut Option<Verifying>, id: u64) -> Option<Verifying> {
    if slot.as_ref().is_some_and(|pending| pending.id == id) { slot.take() } else { None }
}
#[cfg(test)]
mod verification_tests {
    use super::*;
    #[test]
    fn local_updates_repair_missing_and_older_firefox_builds() {
        let root = std::env::temp_dir().join(format!("myle-extension-versions-{}", uuid::Uuid::new_v4()));
        let bundled = root.join("bundled");
        let local = root.join("local");
        for dir in [&bundled, &local, &bundled.join("firefox")] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("manifest.json"), r#"{"version":"10.0.6"}"#).unwrap();
        }
        assert!(local_extension_outdated(&local, &bundled), "older installs omitted the Firefox folder");
        std::fs::create_dir_all(local.join("firefox")).unwrap();
        std::fs::write(local.join("firefox/manifest.json"), r#"{"version":"10.0.5"}"#).unwrap();
        assert!(local_extension_outdated(&local, &bundled), "Chromium may be current while Firefox is old");
        std::fs::write(local.join("firefox/manifest.json"), r#"{"version":"10.0.6"}"#).unwrap();
        assert!(!local_extension_outdated(&local, &bundled));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn cancelling_master_verification_clears_only_its_own_waiter() {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let mut slot = Some(Verifying { id: 2, site: "new.example".into(), what: Confirming::Passkey, reply });
        assert!(take_verification(&mut slot, 1).is_none(), "the newer prompt must survive an older cancellation");
        assert_eq!(slot.as_ref().unwrap().id, 2);
        drop(take_verification(&mut slot, 2));
        assert!(slot.is_none());
        assert!(answer.await.is_err(), "its master-password receiver is released on cancellation");
    }
}
impl Drop for VerificationGuard<'_> {
    fn drop(&mut self) {
        let mut slot = VERIFYING.lock().unwrap_or_else(|p| p.into_inner());
        let _ = take_verification(&mut slot, self.id);
        drop(slot);
        let _ = self.app.emit(VERIFY_CANCELLED_EVENT, self.id);
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyRequest {
    id: u64,
    site: String,
    what: Confirming,
}
/// What the master password is asked for.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Confirming {
    /// A website's passkey.
    Passkey,
    /// Something of a guarded entry, for a website.
    Entry,
    /// A signature with an SSH key.
    Signature,
}
/// Brings MYLE forward to ask for the master password; true once the right
/// one was typed, false when cancelled or after two minutes. `site`: whose
/// passkey it is for, the name of a guarded entry, or who wants to sign what.
pub(crate) async fn ask_master(app: &AppHandle, site: &str, what: Confirming) -> bool {
    let (reply, answer) = tokio::sync::oneshot::channel();
    let id = NEXT_VERIFY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // A newer request replaces an older one, which is refused.
    *VERIFYING.lock().unwrap_or_else(|p| p.into_inner()) = Some(Verifying { id, site: site.to_string(), what, reply });
    let _guard = VerificationGuard { id, app };
    browser::open_vault(app);
    let _ = app.emit(VERIFY_EVENT, VerifyRequest { id, site: site.to_string(), what });
    matches!(tokio::time::timeout(VERIFY_WAIT, answer).await, Ok(Ok(true)))
}
/// The master password asked for, if a passkey waits for it (the page may
/// open after the request).
#[tauri::command(async)]
pub fn passwords_verify_pending() -> Option<VerifyRequest> {
    VERIFYING
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|pending| VerifyRequest { id: pending.id, site: pending.site.clone(), what: pending.what })
}
/// The page's answer: the master password, or `None` to cancel. A wrong
/// password is an error and the request stays.
#[tauri::command]
pub async fn passwords_verify_answer(
    state: State<'_, PasswordsState>,
    id: u64,
    master: Option<String>,
) -> Result<(), String> {
    let take = || {
        let mut slot = VERIFYING.lock().unwrap_or_else(|p| p.into_inner());
        take_verification(&mut slot, id)
    };
    let Some(master) = master else {
        if let Some(pending) = take() {
            let _ = pending.reply.send(false);
        }
        return Ok(());
    };
    if passwords_verify_pending().is_none_or(|pending| pending.id != id) {
        return Err("That request has expired. Try the passkey again.".into());
    }
    let master = zeroize::Zeroizing::new(master);
    state.with_blocking(move |vault| vault.verify_master(&master)).await?;
    if let Some(pending) = take() {
        let _ = pending.reply.send(true);
    }
    Ok(())
}
/// Removes one passkey from a login.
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
/// A program's .exe, picked in a dialog, for linking a login to it.
#[tauri::command]
pub async fn passwords_pick_program(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("The program this login is for")
            .add_filter("Programs", &["exe"])
            .blocking_pick_file()
            .map(|path| path.into_path().map(|path| path.to_string_lossy().into_owned()).map_err(|e| e.to_string()))
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command(async)]
pub fn passwords_list(state: State<'_, PasswordsState>) -> Result<Vec<Summary>, String> {
    // Read again after every sync, so it says nothing about the user.
    state.with_quiet(Vault::summaries)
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
pub fn passwords_history(
    state: State<'_, PasswordsState>,
    id: String,
) -> Result<Vec<OldPassword>, String> {
    state.with(|vault| {
        let old = vault.history(&id)?;
        vault.note(What::Shown, &id, "history", "");
        Ok(old)
    })
}
/// Copies one of an entry's values straight from the vault.
#[tauri::command(async)]
pub fn passwords_copy(
    state: State<'_, PasswordsState>,
    id: String,
    field: String,
) -> Result<(), String> {
    let text = state.with(|vault| match field.as_str() {
        "password" => Ok(vault.password(&id)?),
        "username" => Ok(zeroize::Zeroizing::new(vault.username(&id)?)),
        "totp" => Ok(zeroize::Zeroizing::new(vault.totp(&id)?.now().code)),
        "notes" => vault.notes(&id),
        // One of the entry's own, by its id.
        field => vault.field(&id, field),
    })?;
    clipboard::copy_secret(&text, state.clipboard_time())?;
    if field != "username" {
        state.with(|vault| {
            vault.note(What::Copied, &id, &field, "");
            Ok(())
        })?;
    }
    Ok(())
}
/// The QR code a phone joins the entry's Wi-Fi network with.
#[tauri::command(async)]
pub fn passwords_wifi_qr(state: State<'_, PasswordsState>, id: String) -> Result<myle_vault::qr::Drawn, String> {
    state.with(|vault| {
        let code = vault.wifi_qr(&id)?;
        vault.note(What::Shown, &id, "wifi.password", "");
        Ok(code)
    })
}
/// The entry's 2FA code now; the page asks again when it runs out. Showing
/// it does not keep the vault open: only the user's clicks do.
#[tauri::command(async)]
pub fn passwords_totp(state: State<'_, PasswordsState>, id: String) -> Result<totp::Code, String> {
    state.with_quiet(|vault| Ok(vault.totp(&id)?.now()))
}
/// Whose key it is and how its codes are made, for the editor to show
/// before saving; never the key.
#[tauri::command(async)]
pub fn passwords_totp_check(text: String) -> Result<totp::Info, String> {
    Ok(totp::Totp::parse(&zeroize::Zeroizing::new(text))?.info())
}
/// The 2FA link in a QR code snipped or copied to the clipboard.
#[tauri::command]
pub async fn passwords_totp_scan_clipboard() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let picture = clipboard::read_image()?.ok_or(
            "There is no picture on the clipboard. Snip the QR code with Win+Shift+S, then try again.",
        )?;
        qr::otpauth_in(&picture)
    })
    .await
    .map_err(|e| e.to_string())?
}
/// The 2FA link in a QR code saved as a picture; `None` when the user
/// closed the dialog.
#[tauri::command]
pub async fn passwords_totp_scan_file(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app
            .dialog()
            .file()
            .set_title("A picture of the QR code")
            .add_filter("Pictures", &["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff"])
            .blocking_pick_file()
            .map(|path| path.into_path().map_err(|e| e.to_string()))
            .transpose()?;
        let Some(path) = picked else { return Ok(None) };
        qr::otpauth_in(&qr::grey_from_file(&path)?).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}
/// Copies text the page already has (a generated password), the same way.
#[tauri::command(async)]
pub fn passwords_copy_text(state: State<'_, PasswordsState>, text: String) -> Result<(), String> {
    clipboard::copy_secret(&zeroize::Zeroizing::new(text), state.clipboard_time())
}
#[tauri::command(async)]
pub fn passwords_save(
    state: State<'_, PasswordsState>,
    entry: EntryInput,
) -> Result<String, String> {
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
            vault.delete_all(with_passkeys)
        })
        .await
}
/// Deletes these. They can be brought back for a while (`passwords_deleted`).
#[tauri::command(async)]
pub fn passwords_delete_many(state: State<'_, PasswordsState>, ids: Vec<String>) -> Result<usize, String> {
    state.with(|vault| vault.delete_many(&ids))
}
/// Puts these logins in a folder, or in none for an empty name.
#[tauri::command(async)]
pub fn passwords_move(state: State<'_, PasswordsState>, ids: Vec<String>, folder: String) -> Result<usize, String> {
    state.with(|vault| vault.move_to_folder(&ids, &folder))
}
/// Keeps a login being written, sealed, until it is saved or thrown away
/// (`None`): the vault may lock, or MYLE close, in the middle of it.
#[tauri::command(async)]
pub fn passwords_draft_keep(state: State<'_, PasswordsState>, draft: Option<String>) -> Result<(), String> {
    let draft = draft.map(zeroize::Zeroizing::new);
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
/// What was deleted lately, here or on another device, and can be brought back.
#[tauri::command(async)]
pub fn passwords_deleted(state: State<'_, PasswordsState>) -> Result<Vec<vault::DeletedInfo>, String> {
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
#[tauri::command(async)]
pub fn passwords_generate(options: generator::Options) -> Result<String, String> {
    Ok(generator::generate(&options)?.to_string())
}
/// How the user likes new passwords made (`None`: never said), in the app and
/// in the browser.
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
/// The websites the browser extension never offers to save logins on.
#[tauri::command(async)]
pub fn passwords_never(state: State<'_, PasswordsState>) -> Result<Vec<String>, String> {
    state.with_quiet(|vault| vault.never_sites())
}
#[tauri::command(async)]
pub fn passwords_never_remove(state: State<'_, PasswordsState>, site: String) -> Result<(), String> {
    state.with(|vault| vault.set_never(&site, false))
}
#[tauri::command(async)]
pub fn passwords_strength(password: String) -> strength::Strength {
    strength::strength(&zeroize::Zeroizing::new(password))
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    path: String,
    /// The app's own backup: it needs its password before anything shows.
    backup: bool,
    count: usize,
    /// How many of them are logins; the rest are cards, notes and identities.
    logins: usize,
    /// A few titles and user names, to check it is the right file.
    sample: Vec<(String, String)>,
    /// Logins that bring a 2FA key, passkeys or earlier passwords along.
    with_totp: usize,
    with_passkeys: usize,
    with_history: usize,
    /// What the file has that a vault has no place for ("3 cards").
    left_out: Vec<String>,
}
fn read_import(path: &str) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let backup = Path::new(path).extension().is_some_and(|kind| kind.eq_ignore_ascii_case("myle-vault"));
    if size > if backup { MAX_BACKUP_BYTES } else { MAX_IMPORT_BYTES } {
        return Err("That file is too large to be a password export.".into());
    }
    std::fs::read_to_string(path).map_err(|_| "That file could not be read as text.".to_string())
}
/// Asks for an export file and shows what it holds, without importing.
#[tauri::command]
pub async fn passwords_import_pick(
    app: AppHandle,
    state: State<'_, PasswordsState>,
) -> Result<Option<ImportPreview>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Import passwords")
            .add_filter("Password exports", &["csv", "json", "myle-vault"])
            .blocking_pick_file()
            .map(|path| path.into_path().map_err(|e| e.to_string()))
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())??;
    let Some(path) = picked else { return Ok(None) };
    let path = path.to_string_lossy().into_owned();
    *state.picked_import.lock().unwrap_or_else(|p| p.into_inner()) = Some(path.clone());
    let text = zeroize::Zeroizing::new(read_import(&path)?);
    if import::is_backup(&text) {
        return Ok(Some(ImportPreview {
            path,
            backup: true,
            count: 0,
            logins: 0,
            sample: Vec::new(),
            with_totp: 0,
            with_passkeys: 0,
            with_history: 0,
            left_out: Vec::new(),
        }));
    }
    let import::Parsed { entries, left_out } = import::parse(&text)?;
    let entries = zeroize::Zeroizing::new(entries);
    let with = |has: fn(&vault::Entry) -> bool| entries.iter().filter(|entry| has(entry)).count();
    Ok(Some(ImportPreview {
        path,
        backup: false,
        count: entries.len(),
        logins: with(vault::Entry::is_login),
        with_totp: with(|entry| !entry.totp.is_empty()),
        with_passkeys: with(|entry| !entry.passkeys.is_empty()),
        with_history: with(|entry| !entry.history.is_empty()),
        left_out,
        sample: entries
            .iter()
            .take(5)
            .map(|e| (e.title.clone(), e.username.clone()))
            .collect(),
    }))
}
/// Imports the picked file. A backup needs `backup_password`.
#[tauri::command]
pub async fn passwords_import(
    state: State<'_, PasswordsState>,
    path: String,
    backup_password: Option<String>,
) -> Result<vault::Added, String> {
    let backup_password = zeroize::Zeroizing::new(backup_password.unwrap_or_default());
    // Only the file the user picked, never a path the page names. It stays
    // picked until it is in: a wrong backup password is typed again, no more.
    let picked = || state.picked_import.lock().unwrap_or_else(|p| p.into_inner());
    if picked().as_deref() != Some(path.as_str()) {
        return Err("Pick the file to import again.".into());
    }
    let added = state
        .with_blocking(move |vault| {
            let text = zeroize::Zeroizing::new(read_import(&path)?);
            let (entries, files) = if import::is_backup(&text) {
                import::restore(&text, &backup_password)?
            } else {
                (import::parse(&text)?.entries, Default::default())
            };
            let added = vault.add_all(entries)?;
            vault.files_from_backup(&files)?;
            Ok(added)
        })
        .await?;
    *picked() = None;
    Ok(added)
}
/// Writes an encrypted backup of every entry, under its own password. Every
/// password leaves the vault this way, so the master password is asked
/// again first, even while the vault is open. `with_files`: the files on the
/// entries go in too, the ones that are only in the account fetched first.
#[tauri::command]
pub async fn passwords_export(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    password: String,
    master: String,
    with_files: bool,
) -> Result<Option<SavedBackup>, String> {
    let (password, master) = (zeroize::Zeroizing::new(password), zeroize::Zeroizing::new(master));
    check_master(&password)?;
    state
        .with_blocking(move |vault| vault.verify_master(&master))
        .await?;
    let cloud = if with_files { crate::account::cloud(&app).await.unwrap_or(None) } else { None };
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Save a password backup")
            .set_file_name("passwords.myle-vault")
            .add_filter("MYLE backup", &["myle-vault"])
            .blocking_save_file()
            .map(|path| path.into_path().map_err(|e| e.to_string()))
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())??;
    let Some(path) = picked else { return Ok(None) };
    if let Some(cloud) = &cloud {
        myle_vault::files::fetch_all(cloud, &state.cell).await?;
    }
    let target = path.clone();
    let files_missing = state
        .with_blocking(move |vault| {
            let entries = vault.all_entries()?;
            let (files, missing) = if with_files { vault.files_for_backup()? } else { Default::default() };
            write_backup(&target, &entries, &files, &password, KdfParams::new())?;
            let mut prefs = vault.prefs();
            prefs.last_backup_at = vault::now();
            // The backup is there either way.
            let _ = vault.set_prefs(prefs);
            safety::note_export(vault, "An encrypted backup");
            Ok(missing)
        })
        .await?;
    Ok(Some(SavedBackup { path: path.to_string_lossy().into_owned(), files_missing }))
}
/// A backup that was saved, and how many files could not go in it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedBackup {
    path: String,
    files_missing: usize,
}
/// Writes every login as a CSV other password managers import: readable by
/// anyone who opens it, so the master password is asked for again and the page
/// offers to delete it afterwards (`passwords_export_csv_delete`).
#[tauri::command]
pub async fn passwords_export_csv(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    master: String,
) -> Result<Option<String>, String> {
    let master = zeroize::Zeroizing::new(master);
    state.with_blocking(move |vault| vault.verify_master(&master)).await?;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Export passwords as CSV (not encrypted)")
            .set_file_name("passwords.csv")
            .add_filter("CSV", &["csv"])
            .blocking_save_file()
            .map(|path| path.into_path().map_err(|e| e.to_string()))
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())??;
    let Some(path) = picked else { return Ok(None) };
    let target = path.clone();
    state
        .with_blocking(move |vault| {
            let csv = zeroize::Zeroizing::new(import::csv(&vault.all_entries()?, import::CsvLayout::Browser));
            std::fs::write(&target, csv.as_bytes()).map_err(|e| e.to_string())?;
            safety::note_export(vault, "A CSV file, not encrypted");
            Ok(())
        })
        .await?;
    let shown = path.to_string_lossy().into_owned();
    *state.plain_export.lock().unwrap_or_else(|p| p.into_inner()) = Some(path);
    Ok(Some(shown))
}
/// Deletes the CSV just exported, once it is where it was meant to go.
#[tauri::command(async)]
pub fn passwords_export_csv_delete(state: State<'_, PasswordsState>) -> Result<(), String> {
    let mut exported = state.plain_export.lock().unwrap_or_else(|p| p.into_inner());
    let Some(path) = exported.as_ref() else { return Ok(()) };
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!("The file is still there: {error}")),
        _ => {
            *exported = None;
            Ok(())
        }
    }
}
/// Saves the recovery code the page shows, in a file the user picks. True once saved.
#[tauri::command]
pub async fn passwords_recovery_save(app: AppHandle, code: String) -> Result<bool, String> {
    let code = zeroize::Zeroizing::new(code);
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app
            .dialog()
            .file()
            .set_title("Save your recovery code")
            .set_file_name("MYLE recovery code.txt")
            .add_filter("Text", &["txt"])
            .blocking_save_file();
        let Some(path) = picked else { return Ok(false) };
        let path = path.into_path().map_err(|e| e.to_string())?;
        std::fs::write(path, vault::recovery_sheet(&code).as_bytes()).map_err(|e| e.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}
/// Writes the backup and opens it again as a restore would. Only then does it
/// take its name, so one that does not open never replaces one that does.
fn write_backup(path: &Path, entries: &[vault::Entry], files: &std::collections::BTreeMap<String, String>, password: &str, kdf: KdfParams) -> Result<(), String> {
    use std::io::Write;
    let bytes = import::backup(entries, files, password, kdf)?;
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let checked = (|| {
        let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        file.write_all(&bytes).and_then(|()| file.sync_all()).map_err(|e| e.to_string())?;
        drop(file);
        let written = std::fs::read_to_string(&part).map_err(|e| e.to_string())?;
        let (restored, files_back) = import::restore(&written, password)?;
        let restored = zeroize::Zeroizing::new(restored);
        let plain = |entries: &[vault::Entry]| serde_json::to_vec(entries).map(zeroize::Zeroizing::new).map_err(|e| e.to_string());
        if plain(&restored)? != plain(entries)? || files_back != *files {
            return Err("it did not hold every password".to_string());
        }
        std::fs::rename(&part, path).map_err(|e| e.to_string())
    })();
    checked.map_err(|error| {
        let _ = std::fs::remove_file(&part);
        format!("The backup was not saved: {error}")
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> (PasswordsState, PathBuf) {
        let folder = crate::test_dirs::temp_dir(name);
        let file = folder.join("passwords.vault");
        let state = PasswordsState { cell: VaultCell::new(move || Ok(file.clone())), picked_import: Arc::default(), plain_export: Arc::default() };
        (state, folder)
    }

    #[test]
    fn a_backup_takes_its_name_only_once_it_opens() {
        let folder = crate::test_dirs::temp_dir("backup");
        let path = folder.join("passwords.myle-vault");
        let mut kdf = KdfParams::new();
        (kdf.memory, kdf.iterations) = (256, 1);
        let entries = vec![vault::Entry { title: "Mail".into(), password: "secret".into(), ..Default::default() }];
        write_backup(&path, &entries, &Default::default(), "backup password", kdf.clone()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(import::restore(&text, "backup password").unwrap().0[0].password, "secret");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "nothing else is left beside it");
        // No room for a new one: the earlier backup stays as it was.
        std::fs::create_dir(folder.join("passwords.myle-vault.part")).unwrap();
        assert!(write_backup(&path, &entries, &Default::default(), "another", kdf).unwrap_err().starts_with("The backup was not saved"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn another_pages_secret_opens_only_with_the_vault_that_sealed_it() {
        let (own, own_folder) = state("secret");
        assert!(own.seal_secret("a", b"secret").is_none(), "no vault yet");
        own.with_quiet(|vault| vault.create("correct horse battery staple", KdfParams::new()).map(drop)).unwrap();
        let (vault, sealed) = own.seal_secret("a", b"secret").unwrap();
        assert!(!sealed.contains("secret"));
        assert_eq!(own.open_secret("a", &vault, &sealed).unwrap().as_slice(), b"secret");
        assert!(own.open_secret("b", &vault, &sealed).is_none(), "sealed as something else");
        assert!(own.open_secret("a", "another", &sealed).is_none());

        // Another user's vault, though it says it is this one.
        let (other, other_folder) = state("secret-other");
        other.with_quiet(|vault| vault.create("another long passphrase", KdfParams::new()).map(drop)).unwrap();
        let other_vault = other.vault_id().unwrap();
        assert!(other.open_secret("a", &vault, &sealed).is_none());
        assert!(other.open_secret("a", &other_vault, &sealed).is_none());

        own.with_quiet(|vault| { vault.lock(); Ok(()) }).unwrap();
        assert!(own.seal_secret("a", b"secret").is_none() && own.open_secret("a", &vault, &sealed).is_none(), "locked");
        let _ = std::fs::remove_dir_all(own_folder);
        let _ = std::fs::remove_dir_all(other_folder);
    }
}
