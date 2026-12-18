// ! Discord Quests: finishing Discord's sponsored quests from MYLE. ! ! Two of the five quest kinds need nothing but Discord's API — a video quest is ! a timestamp posted every ten seconds, and a mobile-only video quest is the ! same timestamp posted with a phone's client telemetry, which is why it can be ! finished from a Windows PC. The other three need something running on this PC ! as well: a process named like the game, and Rich Presence over Discord's own ! IPC pipe. ! ! - `parser`: Discord's quest JSON → the page's model, all five task kinds. ! - `client`: the quest endpoints, with the desktop and mobile telemetry. ! - `ipc`: Discord's client and its `\\.\pipe\discord-ipc-*` pipe. ! - `games`, `spoof`: the executable Discord watches for, and a dummy process ! that looks like it without the game. ! - `session`, `runner`: what is running, and the engine that runs it. ! - `settings`: the token, sealed with DPAPI, and the page's switches. ! - `cloud`: the switches, and the token sealed with the user's vault, in their MYLE account. ! - `commands`: the `#[tauri::command]` surface the page calls.
mod client;
mod cloud;
mod commands;
mod games;
mod ipc;
mod models;
mod parser;
mod runner;
mod session;
mod settings;
pub(crate) use settings::has_token;
mod spoof;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use models::{AccountInfo, DbSettings, LogLevel, LogLine, Quest, SessionSnapshot};
use session::Session;
pub(crate) use cloud::{pulled as account_pulled, vault_opened};
pub use commands::*;
/// How many of the engine's lines the page can read back.
const LOGS_KEPT: usize = 500;
/// The engine's record on disk too, so a failure the user hits once can be read
/// afterwards, after a restart.
pub(crate) const ENGINE_LOG: &str = "engine.log";
/// It is restarted rather than grown for ever.
const ENGINE_LOG_LIMIT: u64 = 1_048_576;
/// Everything a run shares with the commands: the session, the engine's log,
/// the stop and pause flags, the game list, and the account last seen.
#[derive(Clone, Default)]
pub struct DiscordQuestsState {
    inner: Arc<Inner>,
}
#[derive(Default)]
struct Inner {
    session: Mutex<Session>,
    logs: Mutex<VecDeque<LogLine>>,
    runs: Mutex<RunControl>,
    account: Mutex<Option<AccountInfo>>,
    credentials: tokio::sync::Mutex<()>,
    settings: Mutex<()>,
    /// Discord ended the sign-in the stored token belongs to.
    refused: AtomicBool,
}
#[derive(Default)]
struct RunControl {
    generation: u64,
    flags: Option<Flags>,
}
/// The two switches a run watches: stop, and pause.
#[derive(Clone)]
struct Flags {
    cancel: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    stop: Arc<tokio::sync::Notify>,
}
pub(crate) struct RunPermit {
    state: DiscordQuestsState,
    flags: Flags,
}
impl RunPermit {
    pub(crate) fn flags(&self) -> (&Arc<AtomicBool>, &Arc<AtomicBool>) {
        (&self.flags.cancel, &self.flags.paused)
    }
    pub(crate) fn is_cancelled(&self) -> bool {
        self.flags.cancel.load(Ordering::SeqCst)
    }
    pub(crate) async fn cancelled(&self) {
        if !self.is_cancelled() {
            self.flags.stop.notified().await;
        }
    }
}
impl Drop for RunPermit {
    fn drop(&mut self) {
        self.state.run_control().flags = None;
    }
}
impl DiscordQuestsState {
    pub(crate) fn snapshot(&self) -> SessionSnapshot {
        let session = self.inner.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        session.snapshot()
    }
    /// Runs `f` on the session while nothing else can.
    pub(crate) fn with_session<R>(&self, f: impl FnOnce(&mut Session) -> R) -> R {
        let mut session = self.inner.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&mut session)
    }
    pub(crate) fn is_running(&self) -> bool {
        self.run_control().flags.is_some()
    }
    fn run_control(&self) -> std::sync::MutexGuard<'_, RunControl> {
        self.inner.runs.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    pub(crate) fn run_generation(&self) -> u64 {
        self.run_control().generation
    }
    pub(crate) async fn lock_credentials(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.inner.credentials.lock().await
    }
    pub(crate) fn lock_settings(&self) -> std::sync::MutexGuard<'_, ()> {
        self.inner.settings.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    /// Reserves a run before it can change the account. A stop invalidates scheduled work too.
    pub(crate) fn begin_run(&self, generation: u64) -> Option<RunPermit> {
        let mut runs = self.run_control();
        if runs.flags.is_some() || runs.generation != generation {
            return None;
        }
        let flags = Flags {
            cancel: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            stop: Arc::new(tokio::sync::Notify::new()),
        };
        runs.flags = Some(flags.clone());
        Some(RunPermit { state: self.clone(), flags })
    }
    /// The pause switch of the running session, if there is one.
    pub(crate) fn paused_flag(&self) -> Option<Arc<AtomicBool>> {
        self.run_control().flags.as_ref().map(|flags| flags.paused.clone())
    }
    /// Stops whatever is running, without waiting for it.
    pub(crate) fn request_stop(&self) {
        let mut runs = self.run_control();
        runs.generation = runs.generation.wrapping_add(1);
        if let Some(flags) = runs.flags.as_ref() {
            flags.cancel.store(true, Ordering::SeqCst);
            flags.stop.notify_one();
        }
    }
    pub(crate) fn remember_account(&self, account: Option<AccountInfo>) {
        *self.inner.account.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = account;
    }
    pub(crate) fn set_refused(&self, refused: bool) {
        self.inner.refused.store(refused, Ordering::SeqCst);
    }
    pub(crate) fn is_refused(&self) -> bool {
        self.inner.refused.load(Ordering::SeqCst)
    }
    pub(crate) fn account(&self) -> Option<AccountInfo> {
        self.inner.account.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }
    /// The engine's own record, newest last, at most [`LOGS_KEPT`] lines.
    pub(crate) fn logs(&self) -> Vec<LogLine> {
        self.inner
            .logs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .cloned()
            .collect()
    }
    pub(crate) fn clear_logs(&self) {
        self.inner.logs.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
    }
    /// One line of the engine's record: kept for the page, sent as it happens,
    /// and written down so it survives a restart.
    pub(crate) fn log(&self, app: &AppHandle, level: LogLevel, text: impl Into<String>) {
        let line = LogLine { at: unix_seconds(), level, text: text.into() };
        {
            let mut logs = self.inner.logs.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if logs.len() >= LOGS_KEPT {
                logs.pop_front();
            }
            logs.push_back(line.clone());
        }
        record(&line);
        let _ = app.emit(runner::LOG_EVENT, &line);
    }
    /// The page's whole picture of a session, on every change.
    pub(crate) fn emit_status(&self, app: &AppHandle) {
        let _ = app.emit(runner::STATUS_EVENT, &self.snapshot());
    }
    /// Everything MYLE is holding for this page, let go: called as the app closes.
    pub fn shutdown(&self) {
        self.request_stop();
    }
}
/// Unix seconds, which is what Discord's timestamps become.
pub(crate) fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}
/// Writes one line to the engine's file. A logging failure is never worth
/// raising: the page already has the line.
fn record(line: &LogLine) {
    let Ok(folder) = settings::folder() else {
        return;
    };
    let path = folder.join(ENGINE_LOG);
    if std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() > ENGINE_LOG_LIMIT) {
        let _ = std::fs::remove_file(&path);
    }
    let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    use std::io::Write;
    let level = match line.level {
        LogLevel::Info => "INFO",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERROR",
    };
    let _ = writeln!(file, "{} [{level}] {}", local_clock(), line.text);
}
/// The time as this PC shows it, for a file someone reads.
fn local_clock() -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut now: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: a plain Win32 call filling in a struct we own.
    unsafe { GetLocalTime(&mut now) };
    format!("{:02}:{:02}:{:02}", now.wHour, now.wMinute, now.wSecond)
}
/// The engine's file, for Clear log to empty as well.
pub(crate) fn clear_engine_log() {
    if let Ok(folder) = settings::folder() {
        let _ = std::fs::remove_file(folder.join(ENGINE_LOG));
    }
}
/// Handles a run of MYLE that was started as a fake game's dummy process.
/// `None` means this is an ordinary start of the app.
/// Tidies what an earlier run left in the games folder, and sets the switch to
/// what the user left it at. Called once, on start.
pub fn prepare(app: &AppHandle) {
    let _ = std::thread::spawn(spoof::sweep_stale_cache);
    state_of(app).with_session(|session| session.set_auto_pilot(settings().auto_pilot));
}
/// Auto-Pilot from the app's own start, when the user asked for it: one switch,
/// and every launch after it runs by itself.
pub fn start_pilot_if_wanted(app: AppHandle) {
    let settings = settings();
    if !settings.auto_pilot || settings::token().is_none() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
        start_pilot(&app);
    });
}
/// Auto-Pilot now, when it is switched on and there is a token: after the app
/// started, and again after a new sign-in. A run being stopped is waited for.
pub(crate) fn start_pilot(app: &AppHandle) {
    if !settings().auto_pilot || settings::token().is_none() {
        return;
    }
    let app = app.clone();
    let state = state_of(&app);
    let generation = state.run_generation();
    tauri::async_runtime::spawn(async move {
        for _ in 0..40 {
            if !state.is_running() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        runner::run_pilot(app, generation).await;
    });
}
pub fn run_discord_quest_dummy() -> Option<i32> {
    spoof::run_from_args()
}
/// The page's settings, as they are on disk.
pub(crate) fn settings() -> DbSettings {
    settings::folder().map(|folder| settings::load_settings(&folder)).unwrap_or_default()
}
pub(crate) fn save_settings(new: &DbSettings) -> Result<DbSettings, String> {
    let folder = settings::folder()?;
    let sane = new.clone().sane();
    settings::save_settings(&folder, &sane)?;
    Ok(sane)
}
/// What a dead token is called, here and in the engine's log.
pub(crate) const REFUSED: &str = "Discord ended this sign-in, so MYLE can't use it any more. Connect your Discord account again.";
/// A failed call in words. Discord answers 401 both for a dead token and for a
/// call it will not serve, so it is asked who this is before the token is blamed.
pub(crate) async fn explain(state: &DiscordQuestsState, api: &client::DiscordApi, error: client::ApiError) -> String {
    if !error.unauthorized {
        return error.message;
    }
    if api.account().await.is_err_and(|again| again.unauthorized) {
        state.set_refused(true);
        return REFUSED.into();
    }
    format!("{} The token itself still works, so Discord is refusing that particular call.", error.message)
}
/// A quest's artwork, filled in from Discord's own icon when the quest has none.
pub(crate) fn with_artwork(quest: &mut Quest, game_list: &games::GameList) {
    if quest.image_url.is_none() {
        quest.image_url = game_list.icon_for(&quest.application_id, &quest.game_name);
    }
}
/// Whether the session's pause switch is on right now.
pub(crate) fn is_paused(paused: &Arc<AtomicBool>) -> bool {
    paused.load(Ordering::SeqCst)
}
/// The app's own handle to this state, for a task that outlives a command.
pub(crate) fn state_of(app: &AppHandle) -> DiscordQuestsState {
    app.state::<DiscordQuestsState>().inner().clone()
}
#[cfg(test)]
pub(crate) mod test_support {
    /// The clock's own seconds, for anything that has to look at a real file's age.
    pub fn now_seconds() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_run_at_a_time_and_its_switches_are_private_to_it() {
        let state = DiscordQuestsState::default();
        assert!(!state.is_running());
        let generation = state.run_generation();
        let permit = state.begin_run(generation).expect("the first run starts");
        let (cancel, paused) = permit.flags();
        assert!(state.is_running());
        assert!(state.begin_run(generation).is_none(), "a second run is refused");
        state.paused_flag().unwrap().store(true, Ordering::SeqCst);
        assert!(is_paused(paused));
        assert!(!cancel.load(Ordering::SeqCst));
        state.request_stop();
        assert!(cancel.load(Ordering::SeqCst));
        drop(permit);
        assert!(!state.is_running());
        assert!(state.paused_flag().is_none());
    }
    #[tokio::test]
    async fn stop_revokes_scheduled_work_and_cancels_preparation() {
        let state = DiscordQuestsState::default();
        let pending = state.run_generation();
        state.request_stop();
        assert!(state.begin_run(pending).is_none());

        let preparing = state.begin_run(state.run_generation()).unwrap();
        let (stopped, ()) = tokio::join!(
            tokio::time::timeout(std::time::Duration::from_secs(1), preparing.cancelled()),
            async { state.request_stop() },
        );
        assert!(stopped.is_ok());
        assert!(preparing.is_cancelled());
        drop(preparing);
        assert!(!state.is_running());
    }
    #[test]
    fn the_engines_log_keeps_the_last_lines_and_can_be_cleared() {
        let state = DiscordQuestsState::default();
        assert!(state.logs().is_empty());
        {
            let mut logs = state.inner.logs.lock().unwrap();
            for at in 0..(LOGS_KEPT + 5) {
                logs.push_back(LogLine { at: at as i64, level: LogLevel::Info, text: format!("line {at}") });
                if logs.len() > LOGS_KEPT {
                    logs.pop_front();
                }
            }
        }
        let logs = state.logs();
        assert_eq!(logs.len(), LOGS_KEPT);
        assert_eq!(logs[0].text, "line 5");
        state.clear_logs();
        assert!(state.logs().is_empty());
    }
    #[test]
    fn an_idle_session_is_sent_to_the_page_with_nothing_running() {
        let state = DiscordQuestsState::default();
        let snapshot = state.snapshot();
        assert_eq!(snapshot.state, None);
        assert!(!snapshot.auto_pilot);
        assert!(snapshot.queue.is_empty());
        assert_eq!(snapshot.completed, 0);
    }
    #[test]
    fn the_account_is_kept_without_its_token() {
        let state = DiscordQuestsState::default();
        assert!(state.account().is_none());
        state.remember_account(Some(AccountInfo { id: "1".into(), username: "thomas".into(), display_name: "Thomas".into(), avatar_url: None }));
        assert_eq!(state.account().unwrap().display_name, "Thomas");
        state.remember_account(None);
        assert!(state.account().is_none());
    }
}
