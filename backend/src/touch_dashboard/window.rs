//! The dashboard's window: over the whole touch screen and never in focus, or
//! an ordinary window of the same size where there is no such screen.
use std::time::{Duration, Instant};
use tauri::webview::NewWindowResponse;
use tauri::window::Color;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
};
use webview2_com::ProcessFailedEventHandler;
use windows_sys::Win32::Foundation::HWND;
use super::screens::{self, Pick, Screen};
use super::haste::Haste;
use super::{CHOICE, Dashboard, LABEL, environment, guard, life, owner, store};

const PAGE: &str = "touch-dashboard.html";
const NOT_THE_OWNER: &str = "The Touch Dashboard is only for the app's owner.";
/// A page that keeps breaking is not loaded again for ever.
const BREAKS: usize = 3;
const BREAKS_WITHIN: Duration = Duration::from_secs(60);

/// Opens it on the screen it belongs to, asks which one that is, or brings
/// it to the front. Not from the UI thread, which makes the window.
pub(super) fn open(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(LABEL) {
        bring_forward(&window)?;
        app.state::<Dashboard>().call();
        return Ok(());
    }
    let settings = store::load();
    match screens::pick(&screens::all(), settings.screen.as_deref(), settings.last.as_deref()) {
        Pick::One(screen) => open_on(app, Some(screen)),
        Pick::None => open_on(app, None),
        Pick::Ask(screens) => ask(app, &screens),
    }
}

/// Over `screen`, or without one as an ordinary window.
pub(super) fn open_on(app: &AppHandle, screen: Option<Screen>) -> Result<(), String> {
    let state = app.state::<Dashboard>();
    let _one = state.opening.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(window) = app.get_webview_window(LABEL) {
        return bring_forward(&window);
    }
    life::wake();
    let window = build(app, LABEL, PAGE.into(), "Touch Dashboard", screen.is_some())?;
    let last = screen.as_ref().map(|screen| screen.id.clone());
    let shown = show(&window, screen);
    // Whoever signed out while it was being made finds it closed.
    if shown.is_err() || !owner(app) {
        let _ = window.destroy();
        return shown.and(Err(NOT_THE_OWNER.into()));
    }
    if last.is_some() {
        store::change(|settings| settings.last = last)?;
    }
    Ok(())
}

fn build(app: &AppHandle, label: &str, page: String, title: &str, on_panel: bool) -> Result<WebviewWindow, String> {
    let main = app.get_webview_window("main").ok_or("MYLE's main window is not there.")?;
    let home = main.url().map_err(text)?.origin();
    let environment = environment::with_host_input(&main)?;
    let _until_it_is_made = Haste::begin();
    // The page's own background, so nothing changes colour when it comes (`--bg-0` in tokens.css).
    let background = if crate::game_saves::notice::theme() == "navy" { Color(20, 24, 32, 255) } else { Color(18, 18, 20, 255) };
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(title)
        .inner_size(1024.0, 600.0)
        .min_inner_size(if on_panel { 1.0 } else { 800.0 }, if on_panel { 1.0 } else { 480.0 })
        .visible(false)
        .focused(!on_panel)
        .focusable(!on_panel)
        // Over the taskbar, which Windows can show on every screen.
        .always_on_top(on_panel)
        .skip_taskbar(on_panel)
        .decorations(!on_panel)
        .resizable(!on_panel)
        // "Show the desktop" leaves it alone.
        .minimizable(!on_panel)
        .maximizable(!on_panel)
        .shadow(!on_panel)
        .devtools(cfg!(debug_assertions))
        .background_color(background)
        .data_directory(crate::storage::webview_dir()?)
        .on_navigation(move |url| url.origin() == home && url.path().trim_start_matches('/') == PAGE)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .with_environment(environment.0)
        .build()
        .map_err(text)
}

fn show(window: &WebviewWindow, screen: Option<Screen>) -> Result<(), String> {
    crate::webview_policy::harden(window).map_err(text)?;
    crate::shell_identity::set_window_icon(window);
    load_again_after_a_break(window)?;
    if let Some(screen) = screen {
        return guard::install(window, screen);
    }
    window.center().map_err(text)?;
    window.show().map_err(text)?;
    window.set_focus().map_err(text)
}

/// The process that draws the page can break, or be ended. Then the page is
/// loaded again, in the same window; it asks for its readings anew.
fn load_again_after_a_break(window: &WebviewWindow) -> Result<(), String> {
    let ours = window.clone();
    window
        .with_webview(move |webview| {
            let mut breaks = Vec::<Instant>::new();
            let broke = ProcessFailedEventHandler::create(Box::new(move |view, what| {
                let (Some(view), Some(what)) = (view, what) else { return Ok(()) };
                let mut kind = Default::default();
                // SAFETY: the web view's own thread; the result is a local.
                unsafe { what.ProcessFailedKind(&mut kind)? };
                if !matches!(kind, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE) {
                    return Ok(());
                }
                breaks.retain(|at| at.elapsed() < BREAKS_WITHIN);
                breaks.push(Instant::now());
                if breaks.len() > BREAKS {
                    crate::crash_log::note("Touch Dashboard", "Its page kept breaking, so it was closed.");
                    let _ = ours.destroy();
                    return Ok(());
                }
                // SAFETY: as above.
                unsafe { view.Reload() }
            }));
            let mut token = 0;
            // SAFETY: Tauri runs this on the web view's thread. The handler goes with the web view.
            let added = unsafe { webview.controller().CoreWebView2().and_then(|view| view.add_ProcessFailed(&broke, &mut token)) };
            if let Err(error) = added {
                eprintln!("The dashboard's page will not be loaded again after a break: {error}");
            }
        })
        .map_err(text)
}

fn bring_forward(window: &WebviewWindow) -> Result<(), String> {
    if guard::installed() {
        return guard::call(window);
    }
    window.unminimize().map_err(text)?;
    window.show().map_err(text)?;
    window.set_focus().map_err(text)
}

/// A large number on each of `screens`, until one is touched.
fn ask(app: &AppHandle, screens: &[Screen]) -> Result<(), String> {
    let state = app.state::<Dashboard>();
    let _one = state.opening.lock().unwrap_or_else(|p| p.into_inner());
    if choices(app).next().is_some() {
        return Ok(());
    }
    *state.asked.lock().unwrap_or_else(|p| p.into_inner()) = screens.iter().map(|screen| screen.id.clone()).collect();
    for (number, screen) in (1..).zip(screens) {
        let made = build(app, &format!("{CHOICE}{number}"), format!("{PAGE}?number={number}"), "Touch Dashboard", true).and_then(|window| {
            crate::webview_policy::harden(&window).map_err(text)?;
            // The size once more: another screen can have another scale.
            for _ in 0..2 {
                window.set_position(PhysicalPosition::new(screen.x, screen.y)).map_err(text)?;
                window.set_size(PhysicalSize::new(screen.width, screen.height)).map_err(text)?;
            }
            window.show().map_err(text)
        });
        if made.is_err() || !owner(app) {
            end_choice(app);
            return made.and(Err(NOT_THE_OWNER.into()));
        }
    }
    Ok(())
}
fn choices(app: &AppHandle) -> impl Iterator<Item = WebviewWindow> {
    app.webview_windows().into_iter().filter(|(label, _)| label.starts_with(CHOICE)).map(|(_, window)| window)
}
pub(super) fn end_choice(app: &AppHandle) {
    for window in choices(app) {
        let _ = window.destroy();
    }
}
/// Touched on the screen it is about, or called off on any of them.
pub(super) fn chosen(app: &AppHandle, label: &str, accept: bool) -> Result<(), String> {
    let number = label.strip_prefix(CHOICE).and_then(|number| number.parse::<usize>().ok()).ok_or("No screen was asked about.")?;
    let screen = app.state::<Dashboard>().asked.lock().unwrap_or_else(|p| p.into_inner()).get(number.wrapping_sub(1)).cloned();
    end_choice(app);
    if !accept {
        return Ok(());
    }
    let screen = screen.ok_or("No screen was asked about.")?;
    store::change(|settings| settings.screen = Some(screen))?;
    open(app)
}

pub(super) fn handle(window: &WebviewWindow) -> Result<HWND, String> {
    window.hwnd().map(|window| window.0).map_err(text)
}

pub(super) fn text(error: tauri::Error) -> String {
    error.to_string()
}
