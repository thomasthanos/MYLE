//! From the first moment to the open window. The splash comes first and
//! alone, so that two web views never compete for the first paint; the main
//! window loads behind it, and takes its place as soon as its page has drawn
//! and the updater has nothing worth waiting for.
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use crate::{shell_identity, startup, storage, tray, webview_memory, webview_policy, window_placement, window_sizing};

/// How far the start has come: the splash's line shows it.
#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Stage {
    /// The splash is on screen, and the main window is being made.
    Window = 1,
    /// It is there; its page loads.
    Page = 2,
    /// The page runs and asks for what it shows first.
    Data = 3,
    /// It has drawn.
    Ready = 4,
}
static STAGE: AtomicU8 = AtomicU8::new(0);
/// The updater lets the window open.
static MAY_OPEN: AtomicBool = AtomicBool::new(false);
static MAIN_READY: AtomicBool = AtomicBool::new(false);
static OPEN: AtomicBool = AtomicBool::new(false);
/// The main page has drawn behind the splash; the updater listens for it.
pub(crate) static MAIN_DRAWN: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// The splash shows itself with its first frame, or without one after this long.
const SPLASH_WAIT: Duration = Duration::from_millis(500);
/// The window fades in over the splash (`App.svelte`), which goes once the page
/// says that it is covered, or after this long.
const COVERED_BY: Duration = Duration::from_millis(1500);
static COVERED: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// Given to the copy that tries once more after the first window could not be made.
const RETRY: &str = "--start-retry";
const RETRY_WAIT: Duration = Duration::from_millis(1500);
/// Shows the splash's buttons. It works without the splash's own script,
/// which may be what failed.
const RECOVERY: &str = r#"(() => {
  const box = document.getElementById("startup-recovery");
  if (!box || !box.hidden) return;
  box.hidden = false;
  for (const name of ["restart", "close"]) {
    document.getElementById("startup-" + name).onclick = () => window.__TAURI_INTERNALS__.invoke("startup_" + name);
  }
})()"#;

/// Debug builds say when each step of the start was reached.
fn trace(what: &str) {
    #[cfg(debug_assertions)]
    println!("[start] {what} at {} ms", crate::STARTED.get_or_init(std::time::Instant::now).elapsed().as_millis());
    #[cfg(not(debug_assertions))]
    let _ = what;
}
pub(crate) fn reached(app: &AppHandle, stage: Stage) {
    let stage = stage as u8;
    trace(&format!("stage {stage}"));
    if STAGE.fetch_max(stage, Ordering::SeqCst) < stage {
        let _ = app.emit_to("splash", "startup-stage", stage);
    }
}
/// Whether the main window has taken the splash's place.
pub(crate) fn is_open() -> bool {
    OPEN.load(Ordering::SeqCst)
}
fn retried() -> bool {
    std::env::args_os().any(|arg| arg == RETRY)
}
/// The second try gives Windows a moment first.
pub(crate) fn pause_before_retry() {
    if retried() {
        std::thread::sleep(RETRY_WAIT);
    }
}

/// The first window. Without one nothing is on screen and nothing would say
/// why: it is tried once more by a new copy (Windows is often only slow to
/// let go of the web view's profile), and the second time the reason is shown.
pub(crate) fn show_splash(app: &mut tauri::App) {
    let Err(error) = create_splash(app) else { return };
    crate::crash_log::note("start", &error.to_string());
    crate::one_copy::let_go_here();
    let again = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(std::env::args_os().skip(1)).arg(RETRY).spawn());
    if retried() || again.is_err() {
        crate::message_box::tell(
            "MYLE could not open",
            &format!("Windows would not open its window: {error}\n\nRestart your PC and try again. If it stays, repair \"Microsoft Edge WebView2 Runtime\" in Windows Settings, under Installed apps."),
        );
    }
    std::process::exit(1);
}
fn create_splash(app: &mut tauri::App) -> tauri::Result<()> {
    let monitor = window_placement::cursor_monitor(app.handle());
    let data_dir = storage::webview_dir().map_err(std::io::Error::other)?;
    // The page's own background, so nothing changes colour when it comes (`--bg-0` in tokens.css).
    let background = if crate::game_saves::notice::theme() == "navy" { Color(20, 24, 32, 255) } else { Color(18, 18, 20, 255) };
    let splash = WebviewWindowBuilder::new(app, "splash", WebviewUrl::App("splash.html".into()))
        .title("MYLE")
        .inner_size(window_sizing::SPLASH_SIZE.width, window_sizing::SPLASH_SIZE.height)
        .resizable(false)
        .maximizable(false)
        .decorations(false)
        .shadow(true)
        .visible(false)
        .devtools(cfg!(debug_assertions))
        .background_color(background)
        .data_directory(data_dir)
        .on_page_load(|splash, load| {
            trace(&format!("splash page {:?}", load.event()));
            if matches!(load.event(), tauri::webview::PageLoadEvent::Finished) {
                show(&splash);
            }
        })
        .build()?;
    trace("splash built");
    // Off the middle is still a start.
    if let Err(error) = window_sizing::center_splash(&splash, monitor) {
        eprintln!("Could not centre the splash: {error}");
    }
    webview_policy::harden(&splash)?;
    shell_identity::set_window_icon(&splash);
    // On screen with its page, never as an empty card; without it if the page takes long.
    let late = splash.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SPLASH_WAIT).await;
        show(&late);
    });
    Ok(())
}
fn show(splash: &tauri::WebviewWindow) {
    static SHOWN: AtomicBool = AtomicBool::new(false);
    if !SHOWN.swap(true, Ordering::SeqCst) {
        trace("splash shown");
        let _ = splash.show();
    }
}
/// The main window, hidden until it takes over. Once only.
async fn create_main(app: &AppHandle) -> tauri::Result<()> {
    static CREATING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _creating = CREATING.lock().await;
    if app.get_webview_window("main").is_some() {
        return Ok(());
    }
    reached(app, Stage::Window);
    let data_dir = storage::webview_dir().map_err(std::io::Error::other)?;
    let main = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("MYLE")
        .inner_size(1280.0, 720.0)
        .min_inner_size(window_sizing::MIN_WIDTH, window_sizing::MIN_HEIGHT)
        .center()
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .visible(false)
        .devtools(cfg!(debug_assertions))
        .background_color(Color(0, 0, 0, 0))
        .data_directory(data_dir)
        .build()?;
    if let Err(error) = webview_policy::harden(&main) {
        let _ = main.destroy();
        return Err(error);
    }
    shell_identity::set_window_icon(&main);
    // At its own size from the start: the page is laid out once, not again as it opens.
    if let Err(error) = fit(&main) {
        eprintln!("The window could not be sized yet: {error}");
    }
    reached(app, Stage::Page);
    Ok(())
}
/// The size and place the main window has on the splash's screen.
fn fit(main: &tauri::WebviewWindow) -> tauri::Result<()> {
    let splash = main.app_handle().get_webview_window("splash");
    window_sizing::fit_to_screen(main, splash.and_then(|window| window.current_monitor().ok().flatten()))
}

/// Runs the start behind the splash, and keeps an eye on it.
pub(crate) fn begin(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        crate::updater::at_startup(&handle).await;
        MAY_OPEN.store(true, Ordering::SeqCst);
        if let Err(error) = open(&handle).await {
            eprintln!("The main window could not be opened: {error}");
        }
    });
    // A splash whose script never ran, or a page that never draws, must not end in nothing at all.
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        loop {
            if is_open() {
                return;
            }
            let _ = create_main(&handle).await;
            tokio::time::sleep(Duration::from_secs(9)).await;
            if is_open() {
                return;
            }
            if crate::updater::holds_start(&handle) {
                continue;
            }
            MAY_OPEN.store(true, Ordering::SeqCst);
            if MAIN_READY.load(Ordering::SeqCst) && open(&handle).await.is_ok() {
                return;
            }
            if let Some(splash) = handle.get_webview_window("splash") {
                let _ = splash.eval(RECOVERY);
            }
        }
    });
}
/// The main window takes over, once both sides are ready for it.
async fn open(app: &AppHandle) -> tauri::Result<()> {
    if MAY_OPEN.load(Ordering::SeqCst) && MAIN_READY.load(Ordering::SeqCst) {
        static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _opening = OPENING.lock().await;
        if !is_open() {
            show_main(app).await?;
        }
    }
    Ok(())
}
async fn show_main(app: &AppHandle) -> tauri::Result<()> {
    let Some(main) = app.get_webview_window("main") else {
        return Err(std::io::Error::other("The main window is unavailable.").into());
    };
    let splash = app.get_webview_window("splash");
    let mut covered = false;
    if !main.is_visible()? {
        // Where the splash is now: it may have been moved to another screen meanwhile.
        fit(&main)?;
        // Launched by the Startup shortcut: stay out of the way, unless the user chose to have it open at sign-in. With the tray icon, out of the way means there; otherwise minimized in the taskbar.
        let quietly = startup::launched_at_sign_in() && startup::start_minimized();
        if quietly && tray::keep_running() {
            let _ = tray::ensure(app);
            webview_memory::set_hidden(&main, true);
        } else {
            main.show()?;
            if quietly {
                main.minimize()?;
            } else {
                main.set_focus()?;
                covered = true;
            }
        }
    }
    OPEN.store(true, Ordering::SeqCst);
    trace("main shown");
    // The page fades in, and starts what waited for the window.
    let _ = app.emit("myle-shown", ());
    if let Some(splash) = splash {
        if covered {
            let _ = tokio::time::timeout(COVERED_BY, COVERED.notified()).await;
            trace("splash covered");
        }
        // destroy() skips CloseRequested, which would otherwise quit the app.
        splash.destroy()?;
    }
    crate::touch_dashboard::begin(app);
    Ok(())
}

fn only(window: &tauri::WebviewWindow, label: &str) -> Result<(), String> {
    if window.label() == label { Ok(()) } else { Err(format!("Only the {label} window can say this.")) }
}
/// Called by the splash once it is on screen: now the main window loads.
/// Async: a window created from a sync command deadlocks on Windows.
#[tauri::command]
pub async fn splash_shown(window: tauri::WebviewWindow) -> Result<u8, String> {
    only(&window, "splash")?;
    create_main(window.app_handle()).await.map_err(|e| e.to_string())?;
    Ok(STAGE.load(Ordering::SeqCst))
}
/// Called by the main page once it has drawn.
#[tauri::command]
pub async fn main_ready(window: tauri::WebviewWindow) -> Result<(), String> {
    only(&window, "main")?;
    reached(window.app_handle(), Stage::Ready);
    if !MAIN_READY.swap(true, Ordering::SeqCst) {
        MAIN_DRAWN.notify_one();
    }
    open(window.app_handle()).await.map_err(|e| e.to_string())
}
/// Called by the main page once it has faded in over the splash.
#[tauri::command]
pub fn main_entered() {
    COVERED.notify_one();
}
/// The splash's own buttons, when the start does not get anywhere.
#[tauri::command]
pub fn startup_restart(window: tauri::WebviewWindow) -> Result<(), String> {
    only(&window, "splash")?;
    std::env::current_exe()
        .and_then(|exe| std::process::Command::new(exe).args(std::env::args_os().skip(1)).arg(crate::one_copy::TAKES_OVER).spawn())
        .map_err(|error| format!("MYLE could not be started again: {error}"))?;
    // Nothing is open yet that would have to be put away.
    std::process::exit(0)
}
#[tauri::command]
pub fn startup_close(window: tauri::WebviewWindow) -> Result<(), String> {
    only(&window, "splash")?;
    window.app_handle().exit(0);
    Ok(())
}
