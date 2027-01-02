mod account;
mod boot;
mod autoclicker;
mod autologin;
mod apps;
pub mod cleaner;
mod closing;
mod cloud;
mod com;
mod console;
mod disk_analyzer;
mod download;
mod elevated_pipe;
mod elevated_process;
mod firmware_restart;
mod leaving;
mod message_box;
mod one_copy;
mod opening;
pub mod game_saves;
pub mod github_releases;
pub mod crash_log;
/// The optional Windows service that starts the cleanup helpers without a
/// prompt, and its install/remove modes.
pub mod cleanup_service;
pub mod project_backups;
mod maintenance;
mod passwords;
mod paths;
mod processes;
mod publisher_offer;
/// Safe Registry enumeration for the scanners.
mod registry_read;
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
mod touch_dashboard;
mod tray;
mod updater;
mod webview_cache;
mod webview_memory;
mod webview_policy;
mod window_placement;
mod whats_new;
mod window_sizing;
/// Handles a browser starting this program as the password extension's
/// native messaging host. `None` means this is not such a start.
pub fn run_passwords_native_host() -> Option<i32> {
    passwords::browser::run_native_host()
}
/// Handles one running Steam game (Steam Automation) before Tauri starts.
pub fn run_steam_helper() -> Option<i32> {
    steam_automation::helper::run_helper_from_args()
}
/// Handles the Disk Analyzer's fast-scan helper before Tauri starts.
pub fn run_disk_analyzer_helper() -> Option<i32> {
    disk_analyzer::run_elevated_helper_from_args()
}
/// Installs or removes MYLE Sensors, as an administrator, before Tauri starts.
pub fn run_sensors_setup() -> Option<i32> {
    touch_dashboard::run_from_args()
}
use tauri::{AppHandle, Manager, WindowEvent};
fn page_asked(args: &[String]) -> Option<&'static str> {
    if args.iter().any(|a| a == passwords::browser::OPEN_FLAG) {
        Some("password-manager")
    } else if args.iter().any(|a| a == game_saves::notice::OPEN_FLAG) {
        Some("game-saves")
    } else if args.iter().any(|a| a == game_saves::notice::OPEN_STEAM_HELPER_FLAG) {
        Some("steam-helper")
    } else if args.iter().any(|a| a == game_saves::notice::OPEN_SUBTITLES_FLAG) {
        Some("subtitle-translator")
    } else if args.iter().any(|a| a == "--open-system-cleaner") {
        Some("system-cleaner")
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
/// Refuses what is not for the window that asks (`touch_dashboard::allows`).
fn window_gate(
    handler: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if !touch_dashboard::allows(invoke.message.webview_ref().label(), invoke.message.command()) {
            invoke.resolver.reject("This window may not ask for that.");
            return true;
        }
        handler(invoke)
    }
}
/// Everything the app is built from, for its normal run and for a notice.
fn context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}
/// What the notice page shows.
#[tauri::command]
fn notice_data(notice: tauri::State<'_, game_saves::notice::Notice>) -> game_saves::notice::NoticePage {
    game_saves::notice::NoticePage::of(notice.inner())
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
/// Another launch gave its arguments to this copy.
pub(crate) fn launched_again(app: &AppHandle, args: &[String]) {
    // Still starting: the splash. Otherwise the main window, also when it waits in the tray.
    tray::show_window(app);
    // The browser extension (or a myle: link) wants the vault.
    if args.iter().any(|a| a == passwords::browser::OPEN_FLAG) {
        passwords::browser::ask_to_unlock(app);
    } else if let Some(page) = page_asked(args) {
        boot::navigate(app, page);
    }
}
/// When this copy began, for the timings a debug build prints.
#[cfg(debug_assertions)]
pub(crate) static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
pub fn run() {
    #[cfg(debug_assertions)]
    STARTED.get_or_init(std::time::Instant::now);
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
    // A second launch only hands its arguments to the running copy: it must not move, tidy or clear the data and web caches that copy is using.
    if !one_copy::claim() {
        return;
    }
    opening::pause_before_retry();
    let account_state = account::AccountState::default();
    let cleanup = apps::Cleanup::default();
    let jobs = apps::Jobs::default();
    let running = maintenance::Running::default();
    let game_saves_state = game_saves::GameSavesState::default();
    let spotify_hub_state = spotify_hub::SpotifyHubState::default();
    let github_releases_state = github_releases::GithubReleasesState::default();
    let firmware_restart_state = firmware_restart::FirmwareRestartState::default();
    let passwords_state = passwords::PasswordsState::default();
    let passwords_windows_state = passwords::WindowsFillState::default();
    let disk_analyzer_state = disk_analyzer::DiskAnalyzerState::default();
    let autoclicker_state = autoclicker::AutoClickerState::default();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(account_state)
        .manage(jobs.clone())
        .manage(cleanup.clone())
        .manage(apps::creative::GithubTools::default())
        .manage(running.clone())
        .manage(game_saves_state.clone())
        .manage(project_backups::ProjectBackupsState::default())
        .manage(github_releases_state.clone())
        .manage(subtitle_translator::SubtitleTranslator::default())
        .manage(subtitle_translator::player::PlayerState::default())
        .manage(spotify_hub_state.clone())
        .manage(firmware_restart_state)
        .manage(passwords_state.clone())
        .manage(passwords_windows_state.clone())
        .manage(disk_analyzer_state.clone())
        .manage(autoclicker_state.clone())
        .manage(cloud::online_only::OnlineOnlyState::default())
        .manage(steam_helper::commands::SteamHelperState::default())
        .manage(steam_automation::commands::SteamAutomationState::default())
        .manage(updater::Updater::from_settings())
        .manage(touch_dashboard::Dashboard::default())
        .setup({
            let cleanup = cleanup.clone();
            move |app| {
                one_copy::listen(app.handle());
                if let Err(error) = storage::prepare() {
                    eprintln!("Application-data preparation failed: {error}");
                }
                crash_log::settled();
                whats_new::note_previous_install();
                boot::start(app);
                opening::show_splash(app);
                updater::start(app.handle());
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
                opening::begin(app.handle());
                Ok(())
            }
        })
        .on_window_event(|window, event| {
            // Minimized, the page rests; restored, it draws again. Hidden in the tray the window gets events too (the focus, as the splash goes): they must not wake it, `tray::show_window` does.
            if window.label() == "main"
                && let Some(main) = window.app_handle().get_webview_window("main")
            {
                match event {
                    WindowEvent::Resized(_) | WindowEvent::Focused(true) if window.is_visible().unwrap_or(true) => {
                        webview_memory::set_hidden(&main, window.is_minimized().unwrap_or(false));
                    }
                    WindowEvent::ScaleFactorChanged { .. } => shell_identity::set_window_icon(&main),
                    _ => {}
                }
            }
            if window.label() == touch_dashboard::LABEL {
                touch_dashboard::window_event(window, event);
            }
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            match window.label() {
                // Closing the splash (Alt+F4) before the main window is shown would leave a hidden, running app behind, so quit instead.
                "splash" => window.app_handle().exit(0),
                // "Keep running in the tray" on: the app stays next to the clock, so Ctrl+Shift+L and browser filling keep working.
                // The same while the Touch Dashboard is open: MYLE goes once that is closed too.
                "main" if tray::keep_running() || touch_dashboard::is_open(window.app_handle()) => {
                    api.prevent_close();
                    if !tray::keep_running() {
                        touch_dashboard::stays_alone(window.app_handle());
                    }
                    let _ = tray::ensure(window.app_handle());
                    let _ = window.hide();
                    if let Some(main) = window.app_handle().get_webview_window("main") {
                        webview_memory::set_hidden(&main, true);
                    }
                }
                "main" if !leaving::may_go(window.app_handle(), leaving::Why::Close) => api.prevent_close(),
                _ => {}
            }
        })
        .invoke_handler(window_gate(owner_gate(tauri::generate_handler![
            autoclicker::autoclicker_start,
            autoclicker::autoclicker_stop,
            autoclicker::autoclicker_configure,
            autoclicker::autoclicker_page,
            autoclicker::autoclicker_get_status,
            autoclicker::autoclicker_pick_location,
            autoclicker::autoclicker_save_profiles,
            autoclicker::autoclicker_load_profiles,
            opening::splash_shown,
            opening::main_ready,
            opening::main_entered,
            opening::startup_restart,
            opening::startup_close,
            leaving::leaving_shown,
            leaving::leaving_answer,
            game_saves::notice::set_notice_theme,
            taskbar::taskbar_pin_offer,
            taskbar::taskbar_pin,
            taskbar::taskbar_pin_dismiss,
            taskbar::taskbar_open_notification_settings,
            boot::bootstrap_app,
            boot::feature_readiness,
            touch_dashboard::touch_dashboard_status,
            touch_dashboard::touch_dashboard_open,
            touch_dashboard::touch_dashboard_close,
            touch_dashboard::touch_dashboard_feed,
            touch_dashboard::touch_dashboard_show,
            touch_dashboard::touch_dashboard_history,
            touch_dashboard::touch_dashboard_set_options,
            touch_dashboard::touch_dashboard_voice,
            touch_dashboard::touch_dashboard_mute,
            touch_dashboard::touch_dashboard_deafen,
            touch_dashboard::touch_dashboard_volume,
            touch_dashboard::touch_dashboard_silence,
            touch_dashboard::touch_dashboard_favourite,
            touch_dashboard::touch_dashboard_channels,
            touch_dashboard::touch_dashboard_server,
            touch_dashboard::touch_dashboard_star,
            touch_dashboard::touch_dashboard_join,
            touch_dashboard::touch_dashboard_leave,
            touch_dashboard::touch_dashboard_messages,
            touch_dashboard::touch_dashboard_read_messages,
            touch_dashboard::touch_dashboard_connect,
            touch_dashboard::touch_dashboard_media,
            touch_dashboard::touch_dashboard_press,
            touch_dashboard::touch_dashboard_discord,
            touch_dashboard::touch_dashboard_discord_connect,
            touch_dashboard::touch_dashboard_discord_use_old,
            touch_dashboard::touch_dashboard_discord_ask,
            touch_dashboard::touch_dashboard_discord_forget,
            touch_dashboard::touch_dashboard_old_off,
            touch_dashboard::touch_dashboard_sensors,
            touch_dashboard::touch_dashboard_sensors_approve,
            touch_dashboard::touch_dashboard_sensors_use,
            touch_dashboard::touch_dashboard_sensors_remove,
            touch_dashboard::touch_dashboard_fans,
            touch_dashboard::touch_dashboard_name_fan,
            touch_dashboard::touch_dashboard_layouts,
            touch_dashboard::touch_dashboard_save_profile,
            touch_dashboard::touch_dashboard_remove_profile,
            touch_dashboard::touch_dashboard_choose_profile,
            touch_dashboard::touch_dashboard_earlier,
            touch_dashboard::touch_dashboard_restore,
            touch_dashboard::touch_dashboard_games,
            touch_dashboard::touch_dashboard_devices,
            touch_dashboard::touch_dashboard_export,
            touch_dashboard::touch_dashboard_import,
            touch_dashboard::touch_dashboard_add_profiles,
            touch_dashboard::touch_dashboard_set_mode,
            touch_dashboard::touch_dashboard_drawn,
            touch_dashboard::touch_dashboard_put_away,
            touch_dashboard::touch_dashboard_set_screen,
            touch_dashboard::touch_dashboard_set_startup,
            touch_dashboard::touch_dashboard_touch_settings,
            touch_dashboard::touch_dashboard_choose,
            subtitle_translator::subtitle_translator_status,
            subtitle_translator::subtitle_translator_choose_video,
            subtitle_translator::subtitle_translator_import,
            subtitle_translator::queue::subtitle_translator_import_folder,
            subtitle_translator::queue::subtitle_translator_pick_episode,
            subtitle_translator::queue::subtitle_translator_rename_folder,
            subtitle_translator::audio::subtitle_translator_spoken,
            subtitle_translator::make::subtitle_translator_make,
            subtitle_translator::make::subtitle_translator_still,
            subtitle_translator::make::subtitle_translator_frame,
            subtitle_translator::make::subtitle_translator_cost,
            subtitle_translator::subtitle_translator_export,
            subtitle_translator::subtitle_translator_dress,
            subtitle_translator::subtitle_translator_edit,
            subtitle_translator::series::subtitle_translator_names,
            subtitle_translator::series::subtitle_translator_set_names,
            subtitle_translator::resume::subtitle_translator_continue,
            subtitle_translator::resume::subtitle_translator_forget,
            subtitle_translator::subtitle_translator_cues,
            subtitle_translator::subtitle_translator_recheck,
            subtitle_translator::subtitle_translator_cancel,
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
            subtitle_translator::burned::subtitle_translator_burned_plan,
            subtitle_translator::burned::subtitle_translator_burned,
            subtitle_translator::enhance::subtitle_translator_enhance_plan,
            subtitle_translator::enhance::subtitle_translator_locate_video2x,
            subtitle_translator::enhance::subtitle_translator_enhance,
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
            passwords::passwords_browser_open_store,
            passwords::windows_fill::passwords_windows_hotkey_status,
            passwords::windows_fill::passwords_windows_fill,
            passwords::windows_fill::passwords_windows_matches,
            passwords::windows_fill::passwords_windows_link,
            passwords::passwords_pick_program,
            passwords::passwords_status,
            passwords::safety::passwords_confirm,
            passwords::safety::passwords_activity,
            passwords::safety::passwords_activity_set,
            passwords::safety::passwords_activity_forget,
            passwords::safety::passwords_devices,
            passwords::safety::passwords_device_remove,
            passwords::safety::passwords_leaks,
            passwords::safety::passwords_check_leaks,
            passwords::safety::passwords_set_weekly_leak_check,
            passwords::safety::passwords_settle,
            passwords::safety::passwords_change_address,
            passwords::files::passwords_file_add,
            passwords::files::passwords_file_remove,
            passwords::files::passwords_file_places,
            passwords::files::passwords_file_show,
            passwords::files::passwords_file_save,
            passwords::ssh_agent::passwords_ssh_agent,
            passwords::ssh_agent::passwords_ssh_agent_set,
            passwords::ssh_agent::passwords_ssh_git,
            passwords::ssh_agent::passwords_ssh_make,
            passwords::ssh_agent::passwords_ssh_import,
            passwords::emergency::passwords_emergency,
            passwords::emergency::passwords_emergency_requests,
            passwords::emergency::passwords_emergency_ready,
            passwords::emergency::passwords_emergency_invite,
            passwords::emergency::passwords_emergency_confirm,
            passwords::emergency::passwords_emergency_days,
            passwords::emergency::passwords_emergency_answer,
            passwords::emergency::passwords_emergency_end,
            passwords::emergency::passwords_emergency_ask,
            passwords::emergency::passwords_emergency_open,
            passwords::emergency::passwords_emergency_close,
            passwords::emergency::passwords_emergency_value,
            passwords::emergency::passwords_emergency_code,
            passwords::emergency::passwords_emergency_copy,
            passwords::sharing::passwords_spaces,
            passwords::sharing::passwords_space_make,
            passwords::sharing::passwords_space_rename,
            passwords::sharing::passwords_space_leave,
            passwords::sharing::passwords_member_out,
            passwords::sharing::passwords_member_role,
            passwords::sharing::passwords_space_invite,
            passwords::sharing::passwords_invitations,
            passwords::sharing::passwords_invitation_confirm,
            passwords::sharing::passwords_invitation_cancel,
            passwords::sharing::passwords_invitation_look,
            passwords::sharing::passwords_invitation_accept,
            passwords::sharing::passwords_joinings,
            passwords::sharing::passwords_joining_forget,
            passwords::sharing::passwords_move_vault,
            passwords::send::passwords_share_send,
            passwords::send::passwords_shares,
            passwords::send::passwords_share_copy,
            passwords::send::passwords_share_end,
            passwords::send::passwords_username,
            passwords::send::passwords_alias_info,
            passwords::send::passwords_alias_connect,
            passwords::send::passwords_alias_domain,
            passwords::send::passwords_alias_forget,
            passwords::send::passwords_alias_make,
            passwords::passwords_touch,
            passwords::passwords_set_clipboard_seconds,
            passwords::passwords_set_backup_reminder,
            passwords::passwords_delete_many,
            passwords::passwords_move,
            passwords::passwords_draft_keep,
            passwords::passwords_draft,
            passwords::passwords_shared,
            passwords::passwords_export_csv,
            passwords::passwords_export_csv_delete,
            passwords::passwords_recovery_save,
            passwords::passwords_recovery_new,
            passwords::passwords_recovery_use,
            passwords::passwords_deleted,
            passwords::passwords_deleted_restore,
            passwords::passwords_deleted_forget,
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
            passwords::passwords_wifi_qr,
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
            passwords::passwords_delete_all,
            passwords::passwords_generate,
            passwords::passwords_generator,
            passwords::passwords_generator_keep,
            passwords::passwords_never,
            passwords::passwords_never_remove,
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
            publisher_offer::publisher_trust_machine,
            updater::state::update_get,
            updater::state::update_look,
            updater::state::update_retry,
            updater::state::update_cancel,
            updater::state::update_install,
            updater::state::update_later,
            updater::state::update_set_automatic,
            updater::state::update_open_now,
            whats_new::whats_new_pending,
            whats_new::whats_new_notes,
            account::account_profile,
            account::account_access,
            account::account_sign_in,
            account::account_cancel_sign_in,
            account::account_sign_out,
            account::account_pull,
            account::account_push,
            apps::apps_installed,
            apps::apps_installed_mark,
            apps::apps_cancel,
            apps::winget::apps_search,
            apps::winget::apps_package_links,
            apps::winget::apps_install_winget,
            apps::winget::apps_install_ignoring_hash,
            apps::custom::apps_custom_catalog,
            apps::custom::apps_install_custom,
            apps::custom::apps_activate,
            apps::custom::apps_patch_betterdiscord,
            apps::custom::apps_patch_discord_ptb,
            apps::io::apps_export_list,
            apps::io::apps_import_list,
            apps::creative::creative_catalog,
            apps::creative::creative_install,
            apps::creative::creative_clip_studio_status,
            apps::creative::creative_clip_studio_swap_exe,
            apps::creative::creative_github_tool_status,
            apps::creative::creative_github_tool_launch,
            cleaner::cleaner_categories,
            cleaner::cleaner_scan,
            cleaner::cleaner_cancel_scan,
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
            cleaner::health::cleaner_health_recheck,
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
            maintenance::maintenance_cards,
            maintenance::maintenance_run,
            maintenance::maintenance_cancel,
            maintenance::maintenance_running,
            spotify_hub::spotify_hub_get_state,
            spotify_hub::spotify_hub_check_updates,
            spotify_hub::spotify_hub_preview_purge,
            spotify_hub::spotify_hub_run,
            spotify_hub::spotify_hub_cancel,
            autologin::autologin_run,
            firmware_restart::firmware_restart_get_state,
            firmware_restart::firmware_restart_run,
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
            game_saves::watch::game_saves_watch,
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
        ])))
        .build(context())
        .expect("error while building the application");
    app.run(move |app, event| {
        // Downloaded packages are removed once the app is closed.
        if matches!(event, tauri::RunEvent::Exit) {
            // A launch from now on is a start of its own, while this copy puts its things away.
            one_copy::let_go_here();
            // Before anything that takes time: a copied password is not left behind.
            passwords::clipboard::clear_pending();
            // Windows gives a program a few seconds as it shuts down, and then ends it wherever it is. What can wait for the next start does.
            let in_a_hurry = shutting_down();
            // An elevated scan runs in its own process, so it has to be told to stop rather than dying with the window.
            running.stop_all();
            game_saves_state.cancel();
            spotify_hub_state.cancel_all();
            github_releases_state.cancel_all();
            disk_analyzer_state.cancel();
            autoclicker_state.shutdown();
            jobs.cancel_all();
            app.state::<subtitle_translator::SubtitleTranslator>().shutdown(!in_a_hurry);
            app.state::<apps::creative::GithubTools>().shutdown();
            touch_dashboard::leave_discord(app);
            if !in_a_hurry {
                cleanup.run_once();
            }
        }
    });
}
/// What this copy was started with. `std::env::args` ends the program over an argument that is not valid text.
pub fn arguments() -> impl Iterator<Item = String> {
    std::env::args_os().map(|argument| argument.to_string_lossy().into_owned())
}
/// Whether Windows itself is shutting down, or the user signs out.
fn shutting_down() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
    // SAFETY: reads a system setting.
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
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
        assert_eq!(page_asked(&["x".into()]), None);
    }
    #[test]
    fn the_shelved_pages_flags_open_nothing() {
        // Uninstall Apps and Discord Quests are shelved (shelved/).
        assert_eq!(page_asked(&["x".into(), "--open-uninstall-apps".into()]), None);
        assert_eq!(page_asked(&["x".into(), "--open-discord-quests".into()]), None);
    }
}
