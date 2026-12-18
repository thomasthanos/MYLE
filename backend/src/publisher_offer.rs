//! Publisher approval for updates and for existing installs in Settings.
use serde::Serialize;

#[allow(dead_code)]
#[path = "../installer/src/publisher.rs"]
mod publisher;

pub(crate) use publisher::{APPROVAL_REQUIRED, requires_machine_trust, trust_machine};

#[derive(Serialize)]
pub struct PublisherState {
    name: &'static str,
    machine: bool,
}

#[tauri::command(async)]
pub fn publisher_get() -> Option<PublisherState> {
    let exe = std::env::current_exe().ok()?;
    publisher::signs(&exe).then(|| PublisherState {
        name: publisher::NAME,
        machine: publisher::machine_trusted(),
    })
}

#[tauri::command]
pub async fn publisher_trust_machine() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        if !publisher::signs(&exe) {
            return Err("Publisher approval is available in the signed MYLE release.".into());
        }
        publisher::trust_machine()
    })
    .await
    .map_err(|error| error.to_string())?
}
