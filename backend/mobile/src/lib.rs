//! MYLE Passwords: the Password Manager on phones (Android and iOS), over
//! the same vault and account as the Windows app (`myle-vault`). It shows
//! and edits the logins and shows their 2FA codes, keeping them in sync with the PC.

mod account;
mod clipboard;
mod passwords;
mod emergency;
mod files;
mod safety;
mod send;
mod sharing;
mod unlock;
mod update;

use tauri::Manager;
use tauri_plugin_myle_mobile::MobileExt;

/// Android's back button on the first screen: the app closes, and the vault
/// with it.
#[tauri::command]
fn mobile_leave(app: tauri::AppHandle) {
    // Locked first: the vault's keys are wiped as it locks, which ending the process at once would skip.
    if let Some(state) = app.try_state::<passwords::PasswordsState>() {
        let _ = state.cell.with_quiet(|vault| {
            vault.lock();
            Ok(())
        });
    }
    app.exit(0);
}

/// iPhone: the app's folder (the vault, the account's session, Face ID's
/// wrapped key) stays out of iCloud and computer backups; set on the folder,
/// it holds for every file written there later. Android's manifest rules do
/// the same there. Asked at every start, so a folder made again is marked
/// again.
fn keep_out_of_backups(app: &tauri::AppHandle, dir: &std::path::Path) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let app = app.clone();
    let dir = dir.to_string_lossy().into_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = app.myle_mobile().exclude_from_backup(&dir);
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        // Sign-in inside the app, installing updates, fitting the screen.
        .plugin(tauri_plugin_myle_mobile::init());
    #[cfg(mobile)]
    let builder = builder
        .plugin(tauri_plugin_barcode_scanner::init())
        .plugin(tauri_plugin_biometry::init());
    builder
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            keep_out_of_backups(app.handle(), &dir);
            // The Apple Passwords export (plain text) of a share sheet the app was closed under does not stay behind.
            if let Ok(cache) = app.path().app_cache_dir() {
                let _ = std::fs::remove_dir_all(cache.join("export"));
            }
            let passwords = passwords::PasswordsState::new(dir.clone());
            app.manage(account::AccountState::new(dir));
            app.manage(passwords.clone());
            account::listen(app.handle());
            passwords::watch(app.handle().clone(), passwords);
            update::cleanup_old_updates(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            account::account_profile,
            account::account_sign_in,
            account::account_cancel_sign_in,
            account::account_sign_out,
            passwords::passwords_status,
            passwords::passwords_touch,
            passwords::passwords_set_clipboard_seconds,
            passwords::passwords_delete_many,
            passwords::passwords_move,
            passwords::passwords_draft_keep,
            passwords::passwords_draft,
            passwords::passwords_shared,
            passwords::passwords_recovery_save,
            passwords::passwords_recovery_new,
            passwords::passwords_recovery_use,
            passwords::passwords_deleted,
            passwords::passwords_deleted_restore,
            passwords::passwords_deleted_forget,
            passwords::passwords_app_hidden,
            passwords::passwords_create,
            passwords::passwords_unlock,
            passwords::passwords_recover,
            passwords::passwords_change_master,
            passwords::passwords_sync,
            passwords::passwords_use_account_vault,
            passwords::passwords_lock,
            passwords::passwords_set_auto_lock,
            passwords::passwords_set_website_icons,
            passwords::passwords_icons,
            passwords::passwords_list,
            passwords::passwords_reveal,
            safety::passwords_confirm,
            safety::passwords_activity,
            safety::passwords_activity_set,
            safety::passwords_activity_forget,
            safety::passwords_devices,
            safety::passwords_device_remove,
            safety::passwords_leaks,
            safety::passwords_check_leaks,
            safety::passwords_set_weekly_leak_check,
            safety::passwords_settle,
            safety::passwords_change_address,
            files::passwords_file_add,
            files::passwords_file_remove,
            files::passwords_file_places,
            files::passwords_file_show,
            files::passwords_file_save,
            send::passwords_ssh_make,
            send::passwords_ssh_import,
            emergency::passwords_emergency,
            emergency::passwords_emergency_requests,
            emergency::passwords_emergency_ready,
            emergency::passwords_emergency_invite,
            emergency::passwords_emergency_confirm,
            emergency::passwords_emergency_days,
            emergency::passwords_emergency_answer,
            emergency::passwords_emergency_end,
            emergency::passwords_emergency_ask,
            emergency::passwords_emergency_open,
            emergency::passwords_emergency_close,
            emergency::passwords_emergency_value,
            emergency::passwords_emergency_code,
            emergency::passwords_emergency_copy,
            sharing::passwords_spaces,
            sharing::passwords_space_make,
            sharing::passwords_space_rename,
            sharing::passwords_space_leave,
            sharing::passwords_member_out,
            sharing::passwords_member_role,
            sharing::passwords_space_invite,
            sharing::passwords_invitations,
            sharing::passwords_invitation_confirm,
            sharing::passwords_invitation_cancel,
            sharing::passwords_invitation_look,
            sharing::passwords_invitation_accept,
            sharing::passwords_joinings,
            sharing::passwords_joining_forget,
            sharing::passwords_move_vault,
            send::passwords_share_send,
            send::passwords_shares,
            send::passwords_share_copy,
            send::passwords_share_end,
            send::passwords_username,
            send::passwords_alias_info,
            send::passwords_alias_connect,
            send::passwords_alias_domain,
            send::passwords_alias_forget,
            send::passwords_alias_make,
            passwords::passwords_wifi_qr,
            passwords::passwords_history,
            passwords::passwords_copy,
            passwords::passwords_copy_text,
            passwords::passwords_totp,
            passwords::passwords_totp_check,
            #[cfg(not(target_os = "android"))]
            passwords::passwords_passkey_delete,
            passwords::passwords_save,
            passwords::passwords_delete_all,
            passwords::passwords_export_apple,
            passwords::passwords_generate,
            passwords::passwords_generator,
            passwords::passwords_generator_keep,
            passwords::passwords_strength,
            unlock::passwords_hello_status,
            unlock::passwords_hello_enable,
            unlock::passwords_hello_disable,
            unlock::passwords_hello_unlock,
            update::mobile_update_check,
            update::mobile_update_download,
            update::mobile_update_install,
            mobile_leave,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MYLE Passwords");
}
