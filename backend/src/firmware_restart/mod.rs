//! Restart to BIOS / UEFI, on the System Maintenance page.
mod models;
mod restart;
mod state;
use tauri::{AppHandle, State};
use uuid::Uuid;
use crate::apps::Jobs;
pub use models::{FirmwareRestartOutcome, FirmwareRestartSnapshot};
pub use state::FirmwareRestartState;
#[tauri::command]
pub fn firmware_restart_get_state(state: State<'_, FirmwareRestartState>) -> FirmwareRestartSnapshot {
    restart::snapshot(state.active())
}
#[tauri::command]
pub async fn firmware_restart_run(
    app: AppHandle,
    state: State<'_, FirmwareRestartState>,
    jobs: State<'_, Jobs>,
    maintenance: State<'_, crate::maintenance::Running>,
    game_saves: State<'_, crate::game_saves::GameSavesState>,
) -> Result<FirmwareRestartOutcome, String> {
    let job_id = format!("windows-firmware-restart-{}", Uuid::new_v4().simple());
    // Keep this handle alive through capability detection, UAC and the shutdown.exe result so Install Apps, Spotify Hub and other exclusive maintenance actions cannot begin concurrently.
    let _exclusive = jobs.start_exclusive(&job_id)?;
    // Reserve the independent maintenance and Game Saves lanes for the full UAC/process window. The Game Saves guard holds its cross-process file lock, so a scheduled headless backup cannot race this restart.
    let _maintenance_reservation = maintenance.reserve_for_firmware_restart()?;
    let _game_saves_reservation = crate::game_saves::reserve_operations(&app, &game_saves)?;
    ensure_updater_idle(crate::updater::is_updating(&app))?;
    // The guard clears the Processing state even if spawning, UAC or the native process fails and this function returns early through `?`.
    let _active = state.begin()?;
    restart::restart().await
}
fn ensure_updater_idle(updater_active: bool) -> Result<(), String> {
    if updater_active {
        return Err("Wait for the application update to finish first.".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firmware_restart_preflight_rejects_an_active_updater() {
        assert!(ensure_updater_idle(false).is_ok());
        assert!(ensure_updater_idle(true).is_err());
    }
    #[test]
    fn firmware_restart_ipc_contract_is_camel_case() {
        let snapshot = models::FirmwareRestartSnapshot {
            firmware_type: models::FirmwareType::LegacyBios,
            available: false,
            blocked_reason: Some("Legacy mode".into()),
            active: true,
        };
        assert_eq!(
            serde_json::to_value(snapshot).unwrap(),
            serde_json::json!({
                "firmwareType": "legacyBios",
                "available": false,
                "blockedReason": "Legacy mode",
                "active": true
            })
        );
        assert_eq!(
            serde_json::to_value(models::FirmwareRestartOutcome {
                result: models::FirmwareRestartResult::NeedsAdmin,
                note: None,
            })
            .unwrap(),
            serde_json::json!({ "result": "needsAdmin", "note": null })
        );
    }
}
