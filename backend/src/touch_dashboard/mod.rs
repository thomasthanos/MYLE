//! The Touch Dashboard: a second window of MYLE for a small touch screen, to
//! be used while a game has the focus. Owner-only. The plan is in
//! `docs/plans/touch-dashboard.md`.
mod cursor;
mod environment;
mod fingers;
mod guard;
mod life;
mod screens;
mod stay;
mod store;
mod trace;
mod window;

pub(crate) use life::{begin, reopen_argument};

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent};
use myle_sensors::{Sampler, Snapshot};

pub(crate) const LABEL: &str = "touch-dashboard";
/// The windows that ask which screen it is, with their number at the end.
const CHOICE: &str = "touch-dashboard-choice-";
/// Tells MYLE's main window that the dashboard opened, closed, or went out of sight.
const CHANGED: &str = "touch-dashboard-changed";
const EVERY: Duration = Duration::from_secs(1);
/// The processor's load needs two points in time: the first one comes sooner.
const FIRST: Duration = Duration::from_millis(300);

/// Which of these commands each window may use.
const FROM_MAIN: &[&str] = &[
    "touch_dashboard_status",
    "touch_dashboard_open",
    "touch_dashboard_close",
    "touch_dashboard_set_startup",
    "touch_dashboard_set_screen",
    "touch_dashboard_touch_settings",
];
const FROM_DASHBOARD: &[&str] = &[
    "touch_dashboard_feed",
    "touch_dashboard_set_mode",
    "touch_dashboard_drawn",
    "touch_dashboard_put_away",
    "touch_dashboard_close",
];
const FROM_CHOICE: &[&str] = &["touch_dashboard_choose"];
/// Every window can call every command of the app. This one shows things to
/// whoever stands beside it, so it gets its own few and nothing else: not a
/// password, not a file. The dashboard's commands answer nobody else.
pub(crate) fn allows(window: &str, command: &str) -> bool {
    match window {
        LABEL => FROM_DASHBOARD.contains(&command),
        "main" => !command.starts_with("touch_dashboard_") || FROM_MAIN.contains(&command),
        choice if choice.starts_with(CHOICE) => FROM_CHOICE.contains(&command),
        _ => !command.starts_with("touch_dashboard_"),
    }
}

#[derive(Default)]
pub(crate) struct Dashboard {
    /// One opening at a time: a second press finds the window of the first.
    /// Held off the UI thread only, which makes the window.
    opening: Mutex<()>,
    /// The screens that are asked about, by the number on them.
    asked: Mutex<Vec<String>>,
    /// How often it was called while it was open: the page answers with a blink.
    called: AtomicU32,
    /// The readings on their way to the page. They stop when this is dropped,
    /// and one is sent at once when it is spoken to.
    feed: Mutex<Option<mpsc::Sender<()>>>,
    /// The main window was closed, and MYLE stays for the dashboard alone.
    alone: AtomicBool,
}
impl Dashboard {
    fn say_now(&self) {
        if let Some(feed) = self.feed.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            let _ = feed.send(());
        }
    }
    fn call(&self) {
        self.called.fetch_add(1, Ordering::SeqCst);
        self.say_now();
    }
    fn feed_from(&self, feed: Option<mpsc::Sender<()>>) {
        *self.feed.lock().unwrap_or_else(|p| p.into_inner()) = feed;
    }
}

fn owner(app: &AppHandle) -> bool {
    app.state::<crate::account::AccountState>().is_owner(app)
}
pub(crate) fn is_open(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL).is_some()
}
/// Closes it, whoever asks: the page, MYLE, or a sign-out.
pub(crate) fn close(app: &AppHandle) {
    window::end_choice(app);
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.destroy();
    }
}
/// The main window is put away instead of closed, while the dashboard is open.
pub(crate) fn stays_alone(app: &AppHandle) {
    app.state::<Dashboard>().alone.store(true, Ordering::SeqCst);
}
/// What Windows does with the dashboard's window. On a touch screen `guard` sees more of it.
pub(crate) fn window_event(window: &tauri::Window, event: &WindowEvent) {
    match event {
        WindowEvent::Destroyed => closed(window.app_handle()),
        WindowEvent::Resized(_) if !guard::installed() => {
            if let Some(ours) = window.app_handle().get_webview_window(LABEL) {
                life::in_sight(&ours, !window.is_minimized().unwrap_or(false));
            }
        }
        _ => {}
    }
}
/// The window is gone. If MYLE stayed only for it, MYLE goes as well.
fn closed(app: &AppHandle) {
    let state = app.state::<Dashboard>();
    state.feed_from(None);
    let _ = app.emit_to("main", CHANGED, ());
    let main_shows = app.get_webview_window("main").is_some_and(|main| main.is_visible().unwrap_or(false));
    match next(state.alone.swap(false, Ordering::SeqCst), crate::tray::keep_running(), main_shows) {
        Next::Nothing => {}
        Next::NoIcon => crate::tray::remove(app),
        // With work still going on, its page asks first.
        Next::Leave if crate::leaving::may_go(app, crate::leaving::Why::Close) => app.exit(0),
        Next::Leave => {}
    }
}
#[derive(Debug, PartialEq)]
enum Next {
    Nothing,
    /// The main window was opened again from the icon beside the clock, which was there for the dashboard.
    NoIcon,
    Leave,
}
/// What comes after the dashboard. `alone`: the main window was closed while it was open.
fn next(alone: bool, keep_running: bool, main_shows: bool) -> Next {
    match (alone, keep_running, main_shows) {
        (true, false, false) => Next::Leave,
        (true, false, true) => Next::NoIcon,
        _ => Next::Nothing,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    open: bool,
    /// Open, and not to be seen: put away, or without its screen.
    away: Option<stay::Away>,
    /// Every screen that is on.
    screens: Vec<screens::Screen>,
    /// The one it goes on. None: it opens as an ordinary window, or asks first.
    screen: Option<String>,
    asks: bool,
    /// The one the user chose, also while that is not there.
    chosen: Option<String>,
    open_with_windows: bool,
    can_open_with_windows: bool,
}
#[tauri::command(async)]
pub(crate) fn touch_dashboard_status(app: AppHandle) -> Status {
    let settings = store::load();
    let screens = screens::all();
    let pick = screens::pick(&screens, settings.screen.as_deref(), settings.last.as_deref());
    Status {
        open: is_open(&app),
        away: stay::away(),
        asks: matches!(pick, screens::Pick::Ask(_)),
        screen: if let screens::Pick::One(screen) = pick { Some(screen.id) } else { None },
        screens,
        chosen: settings.screen,
        // Without MYLE itself nothing opens.
        open_with_windows: settings.open_with_windows && crate::startup::enabled(),
        can_open_with_windows: crate::startup::starts_this_one(),
    }
}
#[tauri::command]
pub(crate) async fn touch_dashboard_open(app: AppHandle) -> Result<(), String> {
    blocking(app, window::open).await
}
/// Making a window waits for the UI thread, so it is done beside the threads that answer commands.
async fn blocking(app: AppHandle, work: impl FnOnce(&AppHandle) -> Result<(), String> + Send + 'static) -> Result<(), String> {
    let handle = app.clone();
    let done = tauri::async_runtime::spawn_blocking(move || work(&handle)).await.map_err(|error| error.to_string())?;
    let _ = app.emit_to("main", CHANGED, ());
    done
}
/// From the icon beside the clock, where nothing else would say that it did not open.
pub(crate) fn open_from_icon(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = touch_dashboard_open(app).await {
            crate::message_box::tell("The Touch Dashboard did not open", &error);
        }
    });
}
/// `None`: found by itself again. A dashboard that is open goes there.
#[tauri::command]
pub(crate) async fn touch_dashboard_set_screen(app: AppHandle, screen: Option<String>) -> Result<(), String> {
    store::change(|settings| settings.screen = screen)?;
    if !is_open(&app) {
        let _ = app.emit_to("main", CHANGED, ());
        return Ok(());
    }
    close(&app);
    for _ in 0..100 {
        if !is_open(&app) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    blocking(app, window::open).await
}
#[tauri::command]
pub(crate) async fn touch_dashboard_set_startup(on: bool) -> Result<(), String> {
    life::set_open_with_windows(on).await
}
/// Windows' own setting for which screen a touch belongs to.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_touch_settings() -> Result<(), String> {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::process::Command::new(std::path::Path::new(&windows).join(r"System32\control.exe"))
        .args(["/name", "Microsoft.TabletPCSettings"])
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}
/// A window that asks which screen it is was touched, or called off.
#[tauri::command]
pub(crate) async fn touch_dashboard_choose(app: AppHandle, window: WebviewWindow, accept: bool) -> Result<(), String> {
    let label = window.label().to_owned();
    blocking(app, move |app| window::chosen(app, &label, accept)).await
}
/// Out of sight until it is called again. It keeps its place and what is on it.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_put_away(window: WebviewWindow) -> Result<(), String> {
    if guard::installed() { guard::put_away(&window) } else { window.minimize().map_err(window::text) }
}
#[tauri::command(async)]
pub(crate) fn touch_dashboard_close(app: AppHandle) {
    // The game gets the keyboard back before the window goes.
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = guard::set_edit(&window, false);
    }
    close(&app);
}

/// Once a second, and whenever something of it changes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reading {
    #[serde(flatten)]
    sensors: Snapshot,
    editing: bool,
    took_focus: bool,
    called: u32,
    trial: Option<trace::Trial>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Begin {
    /// On a touch screen, beside a game; otherwise an ordinary window.
    on_panel: bool,
    /// A debug build: the page shows what the trials need.
    trial: bool,
}
/// The page is there (again) and wants to be told. A page that was loaded anew takes the place of the one before.
#[tauri::command]
pub(crate) fn touch_dashboard_feed(app: AppHandle, state: State<'_, Dashboard>, feed: Channel<Reading>) -> Result<Begin, String> {
    let (tell, told) = mpsc::channel();
    std::thread::Builder::new()
        .name("touch-readings".into())
        .spawn(move || read(&app, &feed, &told))
        .map_err(|error| error.to_string())?;
    state.feed_from(Some(tell));
    trace::begin();
    Ok(Begin { on_panel: guard::installed(), trial: cfg!(debug_assertions) })
}
fn read(app: &AppHandle, feed: &Channel<Reading>, told: &mpsc::Receiver<()>) {
    let mut sampler = Sampler::default();
    let mut wait = FIRST;
    let mut last = Instant::now();
    loop {
        // Nobody looks: nothing is measured until somebody does.
        if life::resting() && told.recv().is_err() {
            return;
        }
        // After a rest, or a sleep of the PC, a load since the last reading would say nothing.
        if last.elapsed() > EVERY * 3 {
            sampler = Sampler::default();
            wait = FIRST;
        }
        last = Instant::now();
        // Signing out closes it at once; this is for a verdict that ran out while it was open.
        if !owner(app) {
            return close(app);
        }
        let reading = Reading {
            sensors: sampler.sample(),
            editing: guard::editing(),
            took_focus: guard::took_focus(),
            called: app.state::<Dashboard>().called.load(Ordering::SeqCst),
            trial: trace::trial(),
        };
        if feed.send(reading).is_err() || matches!(told.recv_timeout(wait), Err(mpsc::RecvTimeoutError::Disconnected)) {
            return;
        }
        wait = EVERY;
    }
}

/// Edit: the dashboard takes the keyboard, and the game waits.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_set_mode(window: WebviewWindow, state: State<'_, Dashboard>, edit: bool) -> Result<(), String> {
    guard::set_edit(&window, edit)?;
    state.say_now();
    Ok(())
}
/// The page has drawn its answer to a touch.
#[tauri::command]
pub(crate) fn touch_dashboard_drawn() {
    trace::drawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every command the app has, as `module::…::name`.
    fn registered() -> Vec<&'static str> {
        let app = include_str!("../lib.rs");
        let list = app.split_once("window_gate(owner_gate(tauri::generate_handler![").expect("the app's commands, behind both gates").1;
        let commands: Vec<_> = list.split_once(']').unwrap().0.split(',').map(str::trim).filter(|path| !path.is_empty()).collect();
        assert!(commands.len() > 200, "{commands:?}");
        commands
    }
    fn name(path: &str) -> &str {
        path.rsplit("::").next().unwrap()
    }

    #[test]
    fn the_dashboard_gets_its_own_commands_and_nothing_else() {
        for path in registered() {
            let ours = path.starts_with("touch_dashboard::");
            assert_eq!(allows(LABEL, name(path)), ours && FROM_DASHBOARD.contains(&name(path)), "{path}");
        }
        assert!(!allows(LABEL, "passwords_list"));
        assert!(!allows(LABEL, "touch_dashboard_open"));
        assert!(!allows(LABEL, "a_command_of_tomorrow"));
    }

    #[test]
    fn every_command_of_the_dashboard_says_who_may_use_it() {
        let ours: Vec<_> = registered().into_iter().filter(|path| path.starts_with("touch_dashboard::")).map(name).collect();
        for command in &ours {
            assert!(command.starts_with("touch_dashboard_") && crate::account::owner::is_owner_only_command(command), "{command}");
            assert!([FROM_MAIN, FROM_DASHBOARD, FROM_CHOICE].iter().any(|list| list.contains(command)), "{command} is for no window");
        }
        for command in FROM_MAIN.iter().chain(FROM_DASHBOARD).chain(FROM_CHOICE) {
            assert!(ours.contains(command), "{command} is not registered");
        }
    }

    #[test]
    fn myle_goes_with_the_dashboard_only_if_it_stayed_for_it() {
        assert_eq!(next(true, false, false), Next::Leave);
        assert_eq!(next(true, false, true), Next::NoIcon, "its window was opened again meanwhile");
        assert_eq!(next(true, true, false), Next::Nothing, "it stays beside the clock anyway");
        assert_eq!(next(false, false, true), Next::Nothing);
        // Hidden for another reason: work that goes on by itself ends MYLE when it is done.
        assert_eq!(next(false, false, false), Next::Nothing);
    }

    #[test]
    fn the_other_windows_keep_theirs() {
        assert!(allows("main", "passwords_list") && allows("main", "touch_dashboard_open"));
        assert!(!allows("main", "touch_dashboard_feed"), "the readings are for the dashboard");
        assert!(allows("splash", "splash_shown"));
        assert!(!allows("splash", "touch_dashboard_open"));
        let choice = format!("{CHOICE}2");
        assert!(allows(&choice, "touch_dashboard_choose"));
        assert!(!allows(&choice, "touch_dashboard_feed") && !allows(&choice, "passwords_list"));
        assert!(!allows("main", "touch_dashboard_choose") && !allows(LABEL, "touch_dashboard_choose"));
    }
}
