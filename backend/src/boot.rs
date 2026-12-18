use crate::account::{self, Profile};
use std::{sync::Mutex, time::Duration};
use tauri::{Emitter, Manager};
use tokio::sync::watch;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FeatureReadiness {
    password_manager: Option<bool>,
    game_saves: Option<bool>,
    discord_quests: bool,
}

#[tauri::command]
pub(crate) async fn feature_readiness(window: tauri::WebviewWindow) -> Result<FeatureReadiness, String> {
    if window.label() != "main" {
        return Err("Feature readiness is available only in the main window.".into());
    }
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || FeatureReadiness {
        password_manager: crate::storage::has_passwords_vault().ok(),
        game_saves: crate::game_saves::configured(&app).ok(),
        discord_quests: crate::discord_quests::has_token()
            && !app.state::<crate::discord_quests::DiscordQuestsState>().is_refused(),
    })
    .await
    .map_err(|error| error.to_string())
}

type AccountSnapshot = Result<Option<Profile>, String>;

struct AccountBoot(watch::Receiver<Option<AccountSnapshot>>);

#[derive(Default)]
struct Launch {
    pending: Option<&'static str>,
    connected: bool,
}

static LAUNCH: Mutex<Launch> = Mutex::new(Launch {
    pending: None,
    connected: false,
});

pub(crate) fn navigate(app: &tauri::AppHandle, page: &'static str) {
    let mut launch = LAUNCH.lock().unwrap_or_else(|error| error.into_inner());
    if !launch.connected {
        launch.pending = Some(page);
        return;
    }
    drop(launch);
    let _ = app.emit_to("main", "myle-navigate", page);
}

pub(crate) fn start(app: &tauri::App) {
    let (sender, receiver) = watch::channel(None);
    app.manage(AccountBoot(receiver));
    let app = app.handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        sender.send_replace(Some(account::account_profile(app.clone(), app.state())));
    });
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Bootstrap {
    page: Option<&'static str>,
    profile_ready: bool,
    profile: Option<Profile>,
    account_error: Option<String>,
}

#[tauri::command]
pub(crate) async fn bootstrap_app(window: tauri::WebviewWindow) -> Result<Bootstrap, String> {
    if window.label() != "main" {
        return Err("Bootstrap is available only in the main window.".into());
    }
    let (page, first_boot) = {
        let mut launch = LAUNCH.lock().unwrap_or_else(|error| error.into_inner());
        let first = !launch.connected;
        let page = launch.pending.take().or_else(|| {
            if first {
                crate::page_asked(&std::env::args().collect::<Vec<_>>())
            } else {
                None
            }
        });
        launch.connected = true;
        (page, first)
    };
    let account = if first_boot {
        let mut receiver = window.state::<AccountBoot>().inner().0.clone();
        match tokio::time::timeout(
            Duration::from_millis(250),
            receiver.wait_for(Option::is_some),
        )
        .await
        {
            Ok(Ok(value)) => (*value).clone(),
            _ => None,
        }
    } else {
        // A webview reload must read the live account instead of replaying the launch snapshot.
        None
    };
    let profile_ready = account.is_some();
    let (profile, account_error) = match account {
        Some(Ok(profile)) => (profile, None),
        Some(Err(error)) => (None, Some(error)),
        None => (None, None),
    };
    Ok(Bootstrap {
        page,
        profile_ready,
        profile,
        account_error,
    })
}
