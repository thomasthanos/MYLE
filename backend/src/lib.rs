mod account;
mod boot;
mod autoclicker;
mod apps;
mod uninstall;
pub mod cleaner;
mod cloud;
mod console;
mod debloat;
mod discord_quests;
mod disk_analyzer;
mod download;
mod elevated_pipe;
pub mod game_saves;
pub mod github_releases;
pub mod crash_log;
/// The optional Windows service that starts the cleanup helpers without a
/// prompt, and its install/remove modes.
pub mod cleanup_service;
pub mod project_backups;
mod maintenance;
mod passwords;
mod publisher_offer;
mod shown_window;
mod shell_identity;
mod shortcut_preferences;
mod spotify_hub;
mod steam_automation;
mod steam_helper;
mod subtitle_translator;
mod startup;
mod taskbar;
mod storage;
#[cfg(test)]
mod test_dirs;
mod temp_leftovers;
mod tray;
mod updater;
mod webview_cache;
mod webview_memory;
mod webview_policy;
mod window_placement;
mod whats_new;
mod window_sizing;
mod windows_optimization;
/// Handles a browser starting this program as the password extension's
/// native messaging host. `None` means this is not such a start.
pub fn run_passwords_native_host() -> Option<i32> {
    passwords::browser::run_native_host()
}
/// Handles the debloater's administrator helper before Tauri starts.
pub fn run_debloat_helper() -> Option<i32> {
    debloat::run_elevated_helper_from_args()
}
/// Handles one running Steam game (Steam Automation) before Tauri starts.
pub fn run_steam_helper() -> Option<i32> {
    steam_automation::helper::run_helper_from_args()
}
/// Handles a run of MYLE started as a fake game for a Discord quest.
pub fn run_discord_quest_dummy() -> Option<i32> {
    discord_quests::run_discord_quest_dummy()
}
/// Handles the Disk Analyzer's fast-scan helper before Tauri starts.
pub fn run_disk_analyzer_helper() -> Option<i32> {
    disk_analyzer::run_elevated_helper_from_args()
}
/// Handles the Install Monitor trace collector before Tauri starts.
pub fn run_install_monitor_helper() -> Option<i32> {
    uninstall::monitor::run_helper()
}
/// Handles the administrator helper for stale Steam registrations.
pub fn run_steam_registration_helper() -> Option<i32> {
    uninstall::steam_cleanup::run_helper()
}
/// Handles Uninstall Apps' administrator cleanup helper before Tauri starts.
pub fn run_uninstall_cleanup_helper() -> Option<i32> {
    uninstall::elevated::run_helper_from_args()
}
/// Handles the administrator helper for registered vendor uninstallers.
pub fn run_uninstall_vendor_helper() -> Option<i32> {
    uninstall::vendor::run_helper()
}
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
/// The splash alone: the main window follows once the splash is on screen
/// (`splash_shown`), so the two web views don't compete for the first paint.
fn create_splash(app: &mut tauri::App) -> tauri::Result<()> {
    use tauri::window::Color;
    let monitor = window_placement::cursor_monitor(app.handle());
    let data_dir = storage::webview_dir().map_err(std::io::Error::other)?;
    let splash = WebviewWindowBuilder::new(
        app,
        "splash",
        WebviewUrl::App("splash.html".into()),
    )
    .title("MYLE")
    .inner_size(
        window_sizing::SPLASH_SIZE.width,
        window_sizing::SPLASH_SIZE.height,
    )
    .resizable(false)
    .maximizable(false)
    .decorations(false)
    .shadow(true)
    .visible(false)
    .devtools(cfg!(debug_assertions))
    .background_color(Color(10, 12, 18, 255))
    .data_directory(data_dir)
    .build()?;
    window_sizing::center_splash(&splash, monitor)?;
    webview_policy::harden(&splash)?;
    splash.show()
}
/// The main window, hidden until the hand-over. Once only.
async fn create_main(app: &AppHandle) -> tauri::Result<()> {
    use tauri::window::Color;
    static CREATING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _creating = CREATING.lock().await;
    if app.get_webview_window("main").is_some() {
        return Ok(());
    }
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
    Ok(())
}
/// The splash and shell each report when they are ready to hand over.
static SPLASH_DONE: AtomicBool = AtomicBool::new(false);
static MAIN_READY: AtomicBool = AtomicBool::new(false);
static HANDED_OVER: AtomicBool = AtomicBool::new(false);
/// The main page has drawn behind the splash; the update lookup listens for it.
pub(crate) static MAIN_DRAWN: tokio::sync::Notify = tokio::sync::Notify::const_new();
async fn hand_over(app: &AppHandle) -> tauri::Result<()> {
    if SPLASH_DONE.load(Ordering::SeqCst) && MAIN_READY.load(Ordering::SeqCst) {
        static HANDOVER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _handover = HANDOVER.lock().await;
        if !HANDED_OVER.load(Ordering::SeqCst) {
            show_main(app)?;
            HANDED_OVER.store(true, Ordering::SeqCst);
        }
    }
    Ok(())
}
/// Called by the splash once it is on screen: now the main window loads.
/// Async: a window created from a sync command deadlocks on Windows.
#[tauri::command]
async fn splash_shown(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "splash" {
        return Err("Only the splash can acknowledge its first frame.".into());
    }
    create_main(window.app_handle()).await.map_err(|e| e.to_string())
}
/// Called once the splash is ready to make way for the main window.
#[tauri::command]
async fn finish_startup(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "splash" {
        return Err("Only the splash can finish startup.".into());
    }
    SPLASH_DONE.store(true, Ordering::SeqCst);
    hand_over(window.app_handle()).await.map_err(|e| e.to_string())
}
/// Called by the main page once it has drawn.
#[tauri::command]
async fn main_ready(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the main window can report readiness.".into());
    }
    if !MAIN_READY.swap(true, Ordering::SeqCst) {
        MAIN_DRAWN.notify_one();
    }
    hand_over(window.app_handle()).await.map_err(|e| e.to_string())
}
fn page_asked(args: &[String]) -> Option<&'static str> {
    if args.iter().any(|a| a == passwords::browser::OPEN_FLAG) {
        Some("password-manager")
    } else if args.iter().any(|a| a == game_saves::notice::OPEN_FLAG) {
        Some("game-saves")
    } else if args.iter().any(|a| a == game_saves::notice::OPEN_STEAM_HELPER_FLAG) {
        Some("steam-helper")
    } else if args.iter().any(|a| a == "--open-system-cleaner") {
        Some("system-cleaner")
    } else if args.iter().any(|a| a == uninstall::relaunch::OPEN_FLAG) {
        Some("uninstall-apps")
    } else if args.iter().any(|a| a == game_saves::notice::OPEN_DISCORD_QUESTS_FLAG) {
        Some("discord-quests")
    } else {
        None
    }
}
/// Refuses the owner-only pages' commands (GitHub Releases, Project Backups, Steam Automation) unless the signed-in account is the owner's,
/// by the verdict the backend got from Supabase (`account::owner`). One check for every command, so a command added to
/// those pages later is covered too.
fn owner_gate(
    handler: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if account::owner::is_owner_only_command(invoke.message.command()) {
            let app = invoke.message.webview().app_handle().clone();
            if !app.state::<account::AccountState>().is_owner(&app) {
                invoke
                    .resolver
                    .reject("This page is only for the app's owner. Sign in with the owner's Discord account.");
                return true;
            }
        }
        handler(invoke)
    }
}
/// The app's identifier (`tauri.conf.json`), which names the single-instance
/// plugin's mutex.
const IDENTIFIER: &str = "com.thomasthanos.makeyourlifeeasier";
/// Whether MYLE is running already: the mutex the single-instance plugin
/// holds while it runs (`<identifier>-sim`) exists.
fn already_running() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    let name: Vec<u16> = format!("{IDENTIFIER}-sim").encode_utf16().chain(Some(0)).collect();
    // SAFETY: `name` is NUL-terminated and outlives the call; the handle is closed at once.
    unsafe {
        let mutex = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr());
        if mutex.is_null() {
            return false;
        }
        CloseHandle(mutex);
    }
    true
}
/// Whether the running MYLE takes this launch's arguments: the single-
/// instance plugin's window (`<identifier>-sic`) is there.
fn running_copy_listens() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    let class: Vec<u16> = format!("{IDENTIFIER}-sic").encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = format!("{IDENTIFIER}-siw").encode_utf16().chain(Some(0)).collect();
    // SAFETY: both strings are NUL-terminated and outlive the call.
    !unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) }.is_null()
}
/// Takes the single-instance lock back, for the rest of this process, after
/// the plugin let it go for an update whose new version then closed: a
/// later launch sees this copy and does not start a second one.
pub(crate) fn hold_instance_lock() {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = format!("{IDENTIFIER}-sim").encode_utf16().chain(Some(0)).collect();
    // SAFETY: `name` is NUL-terminated; the handle is kept open until the process ends, which is the point.
    let _ = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
}
/// Everything the app is built from, for its normal run and for a notice.
fn context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}
/// What the notice page shows.
#[tauri::command]
fn notice_data(notice: tauri::State<'_, game_saves::notice::Notice>) -> game_saves::notice::Notice {
    notice.inner().clone()
}
/// The notice closes: by itself, by its ×, or clicked to open its page.
#[tauri::command]
fn notice_done(app: AppHandle, notice: tauri::State<'_, game_saves::notice::Notice>, open: bool) {
    if open {
        game_saves::notice::open_page(notice.kind);
    }
    app.exit(0);
}
/// `Some(exit code)` when this run is a scheduled backup's notice: only its
/// window, which is gone after a few seconds.
pub fn run_game_saves_notice() -> Option<i32> {
    let notice = game_saves::notice::from_args()?;
    let built = tauri::Builder::default()
        .manage(notice)
        .setup(|app| {
            game_saves::notice::create_window(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![notice_data, notice_done])
        .build(context());
    Some(match built {
        Ok(app) => {
            app.run(|_, _| {});
            0
        }
        Err(_) => 1,
    })
}
fn show_main(app: &AppHandle) -> tauri::Result<()> {
    let Some(main) = app.get_webview_window("main") else {
        return Err(std::io::Error::other("The main window is unavailable.").into());
    };
    let splash = app.get_webview_window("splash");
    if !main.is_visible()? {
        // Keep the handover on the splash's monitor even if the pointer moved during startup.
        let monitor = splash
            .as_ref()
            .and_then(|window| window.current_monitor().ok().flatten());
        window_sizing::fit_to_screen(&main, monitor)?;
        // Launched by the Startup shortcut: stay out of the way, unless the user chose to have it open at sign-in. With the tray icon, out of the way means there; otherwise minimized in the taskbar.
        let quietly = startup::launched_at_sign_in() && startup::start_minimized();
        if quietly && tray::keep_running() {
            let _ = tray::ensure(app);
            webview_memory::set_low(&main, true);
        } else {
            main.show()?;
            if quietly {
                main.minimize()?;
            } else {
                main.set_focus()?;
            }
        }
    }
    if let Some(splash) = splash {
        // destroy() skips CloseRequested, which would otherwise quit the app.
        splash.destroy()?;
    }
    // Notify the main webview that the splash has handed over.
    let _ = app.emit("myle-shown", ());
    Ok(())
}
pub fn run() {
    // SAFETY: a valid string, copied by Windows. The process and installed shortcuts share the same identity for taskbar grouping and pinning.
    unsafe {
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
            &windows::core::HSTRING::from(shell_identity::APP_ID),
        );
    }
    // Started at sign-in although starting with Windows is switched off.
    if startup::respect_choice() {
        return;
    }
    // A second launch only hands its arguments to the running copy (the
    // single-instance plugin, below): it must not move, tidy or clear the
    // data and web caches that copy is using.
    let running = already_running();
    // A MYLE that stayed open after an update it could not hand over holds
    // the lock without listening for launches: this one would be a second
    // copy on the same data and web view profile.
    if running && !running_copy_listens() {
        return;
    }
    let account_state = account::AccountState::default();
    let cleanup = apps::Cleanup::default();
    let jobs = apps::Jobs::default();
    let running = maintenance::Running::default();
    let game_saves_state = game_saves::GameSavesState::default();
    let spotify_hub_state = spotify_hub::SpotifyHubState::default();
    let github_releases_state = github_releases::GithubReleasesState::default();
    let windows_optimization_state = windows_optimization::WindowsOptimizationState::default();
    let passwords_state = passwords::PasswordsState::default();
    let passwords_windows_state = passwords::WindowsFillState::default();
    let disk_analyzer_state = disk_analyzer::DiskAnalyzerState::default();
    let autoclicker_state = autoclicker::AutoClickerState::default();
    let app = tauri::Builder::default()
        // Must be registered first. A second launch focuses the running app.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // Still starting: the splash. Otherwise the main window, also when it waits in the tray.
            let splash = app
                .get_webview_window("splash")
                .filter(|w| w.is_visible().unwrap_or(false));
            match splash {
                Some(splash) => {
                    let _ = splash.set_focus();
                }
                None => tray::show_window(app),
            }
            // The browser extension (or a myle: link) wants the vault.
            if args.iter().any(|a| a == passwords::browser::OPEN_FLAG) {
                passwords::browser::ask_to_unlock(app);
            } else if let Some(page) = page_asked(&args) {
                boot::navigate(app, page);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(account_state)
        .manage(jobs.clone())
        .manage(uninstall::UninstallState::default())
        .manage(cleanup.clone())
        .manage(apps::creative::GithubTools::default())
        .manage(running.clone())
        .manage(game_saves_state.clone())
        .manage(project_backups::ProjectBackupsState::default())
        .manage(github_releases_state.clone())
        .manage(subtitle_translator::SubtitleTranslator::default())
        .manage(subtitle_translator::player::PlayerState::default())
        .manage(spotify_hub_state.clone())
        .manage(windows_optimization_state.clone())
        .manage(passwords_state.clone())
        .manage(passwords_windows_state.clone())
        .manage(disk_analyzer_state.clone())
        .manage(autoclicker_state.clone())
        .manage(cloud::online_only::OnlineOnlyState::default())
        .manage(steam_helper::commands::SteamHelperState::default())
        .manage(steam_automation::commands::SteamAutomationState::default())
        .manage(discord_quests::DiscordQuestsState::default())
        .setup({
            let cleanup = cleanup.clone();
            move |app| {
                // The single-instance plugin has claimed the process before any migration.
                if let Err(error) = storage::prepare() {
                    eprintln!("Application-data preparation failed: {error}");
                }
                whats_new::note_previous_install();
                boot::start(app);
                create_splash(app)?;
                passwords::watch(app.handle().clone(), passwords_state.clone());
                passwords::serve_browser(app.handle().clone(), passwords_state.clone());
                passwords::start_windows_fill(app.handle().clone(), passwords_windows_state.clone());
                tray::init(app.handle());
                tray::watch_quit(app.handle().clone());
                // After an update: the "Load unpacked" folder gets the new extension.
                {
                    let handle = app.handle().clone();
                    std::thread::spawn(move || passwords::refresh_local_extension(&handle));
                }
                // A locked file can take several tries to remove. Keep previous-run cleanup off the UI thread.
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    handle.state::<apps::creative::GithubTools>().clear_stale();
                    if let Ok(file) = storage::cleanup_file() {
                        cleanup.init(file);
                    }
                });
                tauri::async_runtime::spawn_blocking(updater::clear_previous_stage);
                tauri::async_runtime::spawn_blocking(|| {
                    // This moves the sealed files without opening the vault or reading its cache.
                    if let Err(error) = storage::passwords_dir() {
                        eprintln!("{error}");
                    }
                });
                updater::sweep_leftovers_later();
                temp_leftovers::sweep_later();
                // While MYLE runs, whoever has opened Steam Game Helper hears about games that have just become free.
                steam_helper::watcher::start(app.handle().clone());
                steam_automation::engine::start(app.handle().clone());
                // The copies an interrupted Discord quest session left behind.
                discord_quests::prepare(app.handle());
                // Auto-Pilot, if the owner asked for it to start by itself.
                discord_quests::start_pilot_if_wanted(app.handle().clone());
                // Recover a failed splash module without exposing a main window that never mounted.
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    loop {
                        if HANDED_OVER.load(Ordering::SeqCst) {
                            return;
                        }
                        if !updater::is_updating() {
                            let _ = create_main(&handle).await;
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(9)).await;
                        if HANDED_OVER.load(Ordering::SeqCst) {
                            return;
                        }
                        if !updater::is_updating() {
                            SPLASH_DONE.store(true, Ordering::SeqCst);
                            if MAIN_READY.load(Ordering::SeqCst) && hand_over(&handle).await.is_ok() {
                                return;
                            }
                            if let Some(splash) = handle.get_webview_window("splash") {
                                let _ = splash.eval("document.getElementById('startup-recovery')?.removeAttribute('hidden')");
                            }
                        }
                    }
                });
                Ok(())
            }
        })
        .on_window_event(|window, event| {
            // Out of sight (minimized), WebView2 keeps less in memory; back in use (restored, focused from the tray), as much as it needs.
            if window.label() == "main"
                && let Some(main) = window.app_handle().get_webview_window("main")
            {
                match event {
                    WindowEvent::Resized(_) => webview_memory::set_low(&main, window.is_minimized().unwrap_or(false)),
                    WindowEvent::Focused(true) => webview_memory::set_low(&main, false),
                    _ => {}
                }
            }
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            match window.label() {
                // Closing the splash (Alt+F4) before the main window is shown would leave a hidden, running app behind, so quit instead.
                "splash" => window.app_handle().exit(0),
                // "Keep running in the tray" on: the app stays next to the clock, so Ctrl+Shift+L and browser filling keep working.
                "main" if tray::keep_running() => {
                    api.prevent_close();
                    let _ = tray::ensure(window.app_handle());
                    let _ = window.hide();
                    if let Some(main) = window.app_handle().get_webview_window("main") {
                        webview_memory::set_low(&main, true);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(owner_gate(tauri::generate_handler![
            autoclicker::autoclicker_start,
            autoclicker::autoclicker_stop,
            autoclicker::autoclicker_configure,
            autoclicker::autoclicker_get_status,
            autoclicker::autoclicker_pick_location,
            autoclicker::autoclicker_save_profiles,
            autoclicker::autoclicker_load_profiles,
            splash_shown,
            finish_startup,
            main_ready,
            taskbar::taskbar_pin_offer,
            taskbar::taskbar_pin,
            taskbar::taskbar_pin_dismiss,
            taskbar::taskbar_open_notification_settings,
            boot::bootstrap_app,
            subtitle_translator::subtitle_translator_status,
            subtitle_translator::subtitle_translator_import,
            subtitle_translator::queue::subtitle_translator_import_folder,
            subtitle_translator::queue::subtitle_translator_pick_episode,
            subtitle_translator::queue::subtitle_translator_run_folder,
            subtitle_translator::queue::subtitle_translator_rename_folder,
            subtitle_translator::audio::subtitle_translator_spoken,
            subtitle_translator::subtitle_translator_translate,
            subtitle_translator::subtitle_translator_cues,
            subtitle_translator::subtitle_translator_recheck,
            subtitle_translator::subtitle_translator_burn,
            subtitle_translator::subtitle_translator_cancel,
            subtitle_translator::subtitle_translator_play,
            subtitle_translator::subtitle_translator_show_file,
            subtitle_translator::subtitle_translator_open_output,
            subtitle_translator::player::subtitle_translator_player_open,
            subtitle_translator::player::subtitle_translator_player_layout,
            subtitle_translator::player::subtitle_translator_player_fullscreen,
            subtitle_translator::player::subtitle_translator_player_enhanced,
            subtitle_translator::player::subtitle_translator_player_load,
            subtitle_translator::player::subtitle_translator_player_status,
            subtitle_translator::player::subtitle_translator_player_control,
            subtitle_translator::player::subtitle_translator_player_import_subtitles,
            subtitle_translator::player::subtitle_translator_player_close,
            subtitle_translator::enhance::subtitle_translator_enhance_plan,
            subtitle_translator::enhance::subtitle_translator_locate_video2x,
            subtitle_translator::enhance::subtitle_translator_enhance,
            subtitle_translator::enhance::subtitle_translator_open_enhancement,
            subtitle_translator::resume::subtitle_translator_resume_enhancement,
            subtitle_translator::resume::subtitle_translator_forget_enhancement,
            subtitle_translator::watched::subtitle_translator_watch_list,
            subtitle_translator::watched::subtitle_translator_watch_save,
            subtitle_translator::watched::subtitle_translator_watch_mark,
            subtitle_translator::watched::subtitle_translator_watch_preferences,
            subtitle_translator::watched::subtitle_translator_watch_import,
            subtitle_translator::watched::subtitle_translator_watch_refresh,
            passwords::passwords_browser_get,
            passwords::passwords_browser_set,
            passwords::passwords_browser_repair,
            passwords::passwords_open_extension_dir,
            passwords::passwords_extension_sync,
            passwords::windows_fill::passwords_windows_hotkey_status,
            passwords::windows_fill::passwords_windows_fill,
            passwords::windows_fill::passwords_windows_matches,
            passwords::windows_fill::passwords_windows_link,
            passwords::passwords_pick_program,
            passwords::passwords_status,
            passwords::passwords_create,
            passwords::passwords_unlock,
            passwords::passwords_hello_status,
            passwords::passwords_hello_enable,
            passwords::passwords_hello_disable,
            passwords::passwords_hello_unlock,
            passwords::passwords_recover,
            passwords::passwords_change_master,
            passwords::passwords_sync,
            passwords::passwords_use_account_vault,
            passwords::passwords_lock,
            passwords::passwords_set_auto_lock,
            passwords::passwords_set_website_icons,
            passwords::icons::passwords_icons,
            passwords::passwords_list,
            passwords::passwords_reveal,
            passwords::passwords_history,
            passwords::passwords_copy,
            passwords::passwords_copy_text,
            passwords::passwords_totp,
            passwords::passwords_totp_check,
            passwords::passwords_totp_scan_clipboard,
            passwords::passwords_totp_scan_file,
            passwords::passwords_verify_pending,
            passwords::passwords_verify_answer,
            passwords::passwords_passkey_delete,
            passwords::passwords_save,
            passwords::passwords_delete,
            passwords::passwords_delete_all,
            passwords::passwords_generate,
            passwords::passwords_strength,
            passwords::passwords_import_pick,
            passwords::passwords_import,
            passwords::passwords_export,
            tray::tray_get,
            tray::tray_set,
            startup::startup_get,
            startup::startup_set_enabled,
            cleanup_service::cleanup_service_installed,
            cleanup_service::cleanup_service_remove,
            startup::startup_set_minimized,
            publisher_offer::publisher_get,
            publisher_offer::publisher_offered,
            publisher_offer::publisher_trust,
            publisher_offer::publisher_trust_machine,
            updater::check_for_update,
            whats_new::whats_new_pending,
            whats_new::whats_new_seen,
            whats_new::whats_new_current,
            updater::install_update,
            account::account_profile,
            account::account_access,
            account::account_sign_in,
            account::account_cancel_sign_in,
            account::account_sign_out,
            account::account_pull,
            account::account_push,
            apps::apps_installed,
            uninstall::uninstall_list,
            uninstall::uninstall_sizes,
            uninstall::uninstall_icon,
            uninstall::uninstall_open_folder,
            uninstall::uninstall_registered_drivers,
            uninstall::uninstall_create_restore_point,
            uninstall::uninstall_start,
            uninstall::uninstall_batch,
            uninstall::uninstall_cancel_queue,
            uninstall::uninstall_preview,
            uninstall::uninstall_preview_all,
            uninstall::uninstall_stale_preview,
            uninstall::uninstall_apply,
            uninstall::uninstall_apply_automatic,
            uninstall::uninstall_history,
            uninstall::uninstall_recheck,
            uninstall::uninstall_restore,
            uninstall::uninstall_open_tool,
            uninstall::relaunch::uninstall_relaunch_normally,
            uninstall::monitor::uninstall_monitor_start,
            uninstall::monitor::uninstall_monitor_stop,
            uninstall::monitor::uninstall_monitor_status,
            uninstall::monitor::uninstall_monitor_logs,
            apps::apps_cancel,
            apps::winget::apps_search,
            apps::winget::apps_package_links,
            apps::winget::apps_install_winget,
            apps::winget::apps_install_ignoring_hash,
            apps::custom::apps_custom_catalog,
            apps::custom::apps_install_custom,
            apps::custom::apps_activate,
            apps::custom::apps_patch_discord_ptb,
            apps::io::apps_export_list,
            apps::io::apps_import_list,
            apps::creative::creative_catalog,
            apps::creative::creative_install,
            apps::creative::creative_clip_studio_restore_available,
            apps::creative::creative_clip_studio_status,
            apps::creative::creative_clip_studio_swap_exe,
            apps::creative::creative_github_tool_status,
            apps::creative::creative_github_tool_available,
            apps::creative::creative_github_tool_launch,
            cleaner::cleaner_categories,
            cleaner::cleaner_scan,
            cleaner::cleaner_scan_elevated,
            cleaner::cleaner_admin_ready,
            cleaner::cleaner_is_elevated,
            cleaner::cleaner_clean,
            cleaner::cleaner_clean_elevated,
            cleaner::cleaner_relaunch_elevated,
            cleaner::downloads::cleaner_downloads_preview,
            cleaner::downloads::cleaner_downloads_delete,
            cleaner::health::cleaner_health_scan,
            cleaner::health::cleaner_health_apply_batch,
            cleaner::health::cleaner_health_restore_list,
            cleaner::health::cleaner_health_restore,
            cleaner::health::cleaner_health_reveal,
            disk_analyzer::disk_analyzer_drives,
            disk_analyzer::disk_analyzer_pick_folder,
            disk_analyzer::disk_analyzer_scan,
            disk_analyzer::disk_analyzer_cancel,
            disk_analyzer::disk_analyzer_clear,
            disk_analyzer::disk_analyzer_children,
            disk_analyzer::disk_analyzer_nodes,
            disk_analyzer::disk_analyzer_trail,
            disk_analyzer::disk_analyzer_treemap,
            disk_analyzer::disk_analyzer_top_files,
            disk_analyzer::disk_analyzer_extensions,
            disk_analyzer::disk_analyzer_path,
            disk_analyzer::disk_analyzer_reveal,
            disk_analyzer::disk_analyzer_delete,
            disk_analyzer::disk_analyzer_delete_permanently,
            cloud::online_only::cloud_storage_status,
            cloud::online_only::cloud_storage_online_only,
            cloud::online_only::cloud_storage_cancel,
            debloat::debloat_status,
            debloat::debloat_restore_point,
            debloat::debloat_run,
            debloat::debloat_undo,
            debloat::debloat_open_store,
            debloat::debloat_start_menu_set,
            debloat::debloat_start_menu_hide_recommended,
            debloat::debloat_start_menu_apply_pins,
            debloat::debloat_start_menu_restore_pins,
            maintenance::maintenance_cards,
            maintenance::maintenance_run,
            maintenance::maintenance_cancel,
            maintenance::maintenance_running,
            spotify_hub::spotify_hub_get_state,
            discord_quests::discord_quests_status,
            discord_quests::discord_quests_session,
            discord_quests::discord_quests_presence,
            discord_quests::discord_quests_account,
            discord_quests::discord_quests_set_token,
            discord_quests::discord_quests_clear_token,
            discord_quests::discord_quests_quests,
            discord_quests::discord_quests_enroll,
            discord_quests::discord_quests_start,
            discord_quests::discord_quests_auto_pilot,
            discord_quests::discord_quests_open_discord,
            discord_quests::discord_quests_pause,
            discord_quests::discord_quests_stop,
            discord_quests::discord_quests_claim,
            discord_quests::discord_quests_settings,
            discord_quests::discord_quests_set_settings,
            discord_quests::discord_quests_logs,
            discord_quests::discord_quests_clear_logs,
            discord_quests::discord_quests_clear_cache,
            spotify_hub::spotify_hub_check_updates,
            spotify_hub::spotify_hub_preview_purge,
            spotify_hub::spotify_hub_run,
            spotify_hub::spotify_hub_cancel,
            windows_optimization::windows_optimization_get_state,
            windows_optimization::windows_optimization_restart_to_firmware,
            game_saves::commands::game_saves_get_state,
            game_saves::commands::game_saves_pick_backup_folder,
            game_saves::commands::game_saves_use_cloud_folder,
            game_saves::commands::game_saves_open_backup_folder,
            game_saves::commands::game_saves_open_game_folder,
            game_saves::commands::game_saves_detect_cloud_folders,
            game_saves::commands::game_saves_refresh_roots,
            game_saves::commands::game_saves_add_root,
            game_saves::commands::game_saves_remove_root,
            game_saves::commands::game_saves_set_schedule,
            game_saves::commands::game_saves_set_game_auto_backup,
            game_saves::commands::game_saves_pick_folder,
            game_saves::commands::game_saves_upsert_custom_game,
            game_saves::commands::game_saves_remove_custom_game,
            game_saves::commands::game_saves_set_path_mapping,
            game_saves::commands::game_saves_remove_path_mapping,
            game_saves::commands::game_saves_scan,
            game_saves::commands::game_saves_update_database,
            game_saves::commands::game_saves_backup,
            project_backups::commands::project_backups_get_state,
            project_backups::commands::project_backups_import,
            project_backups::commands::project_backups_set_provider,
            project_backups::commands::project_backups_pick_folder,
            project_backups::commands::project_backups_save_project,
            project_backups::commands::project_backups_remove_project,
            project_backups::commands::project_backups_set_exclusions,
            project_backups::commands::project_backups_preview,
            project_backups::commands::project_backups_backup,
            project_backups::commands::project_backups_cancel,
            project_backups::commands::project_backups_cancel_preview,
            project_backups::commands::project_backups_start_cloud,
            project_backups::commands::project_backups_list,
            project_backups::commands::project_backups_changes,
            project_backups::commands::project_backups_latest_changes,
            project_backups::commands::project_backups_restore,
            project_backups::commands::project_backups_watch,
            project_backups::commands::project_backups_compare,
            project_backups::commands::project_backups_file_diff,
            project_backups::commands::project_backups_open,
            project_backups::commands::project_backups_scan_candidates,
            project_backups::commands::project_backups_relocate_projects,
            steam_helper::commands::steam_helper_install,
            steam_automation::commands::steam_automation_status,
            steam_automation::commands::steam_automation_sign_in,
            steam_automation::commands::steam_automation_settings,
            steam_automation::commands::steam_automation_set_settings,
            steam_automation::commands::steam_automation_pause,
            steam_automation::commands::steam_automation_library,
            steam_automation::commands::steam_automation_set_started,
            steam_automation::commands::steam_automation_idle_game,
            steam_automation::commands::steam_automation_stop_all,
            steam_automation::commands::steam_automation_drops,
            steam_automation::commands::steam_automation_inventory,
            steam_automation::commands::steam_automation_price,
            steam_automation::commands::steam_automation_list_item,
            steam_automation::commands::steam_automation_listings,
            steam_automation::commands::steam_automation_remove_listing,
            steam_automation::commands::steam_automation_claim,
            steam_automation::commands::steam_automation_achievements,
            steam_automation::commands::steam_automation_set_achievements,
            steam_helper::commands::steam_helper_free,
            steam_helper::commands::steam_helper_picks,
            steam_helper::commands::steam_helper_row,
            steam_helper::commands::steam_helper_more,
            github_releases::commands::github_releases_get_state,
            github_releases::commands::github_releases_sync_export,
            github_releases::commands::github_releases_sync_import,
            github_releases::commands::github_releases_dismiss_import,
            github_releases::commands::github_releases_status,
            github_releases::commands::github_releases_fetch,
            github_releases::commands::github_releases_add_folder,
            github_releases::commands::github_releases_scan_folder,
            github_releases::commands::github_releases_add_repos,
            github_releases::commands::github_releases_remove_repo,
            github_releases::commands::github_releases_set_entry,
            github_releases::commands::github_releases_remote,
            github_releases::commands::github_releases_changes,
            github_releases::commands::github_releases_file_diff,
            github_releases::commands::github_releases_stage,
            github_releases::commands::github_releases_commit,
            github_releases::commands::github_releases_push,
            github_releases::commands::github_releases_pull,
            github_releases::commands::github_releases_cancel,
            github_releases::commands::github_releases_cancel_ci,
            github_releases::commands::github_releases_cancel_scan,
            github_releases::commands::github_releases_ai_commit_message,
            github_releases::commands::github_releases_build_info,
            github_releases::commands::github_releases_build,
            github_releases::commands::github_releases_artifacts,
            github_releases::commands::github_releases_checksum,
            github_releases::commands::github_releases_open_in_editor,
            github_releases::commands::github_releases_reveal,
            github_releases::commands::github_releases_release_info,
            github_releases::commands::github_releases_recent_commits,
            github_releases::commands::github_releases_preflight,
            github_releases::commands::github_releases_ai_notes,
            github_releases::commands::github_releases_release,
            github_releases::commands::github_releases_resume,
            github_releases::commands::github_releases_watch,
            github_releases::commands::github_releases_branches,
            github_releases::commands::github_releases_list_releases,
            github_releases::commands::github_releases_update_release,
            github_releases::commands::github_releases_delete_releases,
            github_releases::commands::github_releases_combine,
            github_releases::commands::github_releases_combine_retry,
            github_releases::commands::github_releases_lone_tags,
            github_releases::commands::github_releases_delete_tags,
            github_releases::commands::github_releases_ai_combine,
            github_releases::commands::github_releases_gh_status,
            github_releases::commands::github_releases_connect_gh,
            github_releases::commands::github_releases_connect_token,
            github_releases::commands::github_releases_disconnect,
            github_releases::commands::github_releases_gh_login,
            github_releases::commands::github_releases_install_tool,
            github_releases::commands::github_releases_ai_get_settings,
            github_releases::commands::github_releases_ai_set_key,
            github_releases::commands::github_releases_ai_remove_key,
            github_releases::commands::github_releases_ai_set_settings,
            github_releases::commands::github_releases_ai_ollama_models,
            github_releases::commands::github_releases_ai_test,
            game_saves::commands::game_saves_restore,
            game_saves::commands::game_saves_undo_last_restore,
            game_saves::commands::game_saves_sync_export,
            game_saves::commands::game_saves_sync_import,
            game_saves::commands::game_saves_cancel,
            game_saves::covers::game_saves_covers
        ]))
        .build(context())
        .expect("error while building the application");
    app.run(move |app, event| {
        // Downloaded packages are removed once the app is closed.
        if matches!(event, tauri::RunEvent::Exit) {
            // An elevated scan runs in its own process, so it has to be told to stop rather than dying with the window.
            running.stop_all();
            game_saves_state.cancel();
            spotify_hub_state.cancel_all();
            github_releases_state.cancel_all();
            disk_analyzer_state.cancel();
            autoclicker_state.shutdown();
            jobs.cancel_all();
            app.state::<uninstall::UninstallState>().monitor.shutdown();
            app.state::<subtitle_translator::SubtitleTranslator>().shutdown();
            app.state::<discord_quests::DiscordQuestsState>().shutdown();
            app.state::<apps::creative::GithubTools>().shutdown();
            cleanup.run_once();
            // A password copied in the last half-minute is not left behind.
            passwords::clipboard::clear_pending();
        }
    });
}
#[cfg(test)]
mod start_page_tests {
    use super::page_asked;
    #[test]
    fn the_helpers_flag_opens_its_page() {
        assert_eq!(page_asked(&["x".into(), "--open-steam-helper".into()]), Some("steam-helper"));
    }
    #[test]
    fn the_other_flags_still_open_theirs() {
        assert_eq!(page_asked(&["x".into(), "--open-game-saves".into()]), Some("game-saves"));
        assert_eq!(page_asked(&["x".into(), "--open-uninstall-apps".into()]), Some("uninstall-apps"));
        assert_eq!(page_asked(&["x".into()]), None);
    }
}
#[cfg(test)]
mod single_instance_tests {
    #[test]
    fn the_mutex_is_named_after_the_apps_identifier() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], super::IDENTIFIER);
    }
    #[test]
    fn a_held_mutex_is_seen() {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::CreateMutexW;
        let name: Vec<u16> = format!("{}-sim", super::IDENTIFIER).encode_utf16().chain(Some(0)).collect();
        // SAFETY: `name` is NUL-terminated; the handle is closed below.
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        assert!(!mutex.is_null());
        assert!(super::already_running());
        // SAFETY: the handle created above.
        unsafe { CloseHandle(mutex) };
    }
}
