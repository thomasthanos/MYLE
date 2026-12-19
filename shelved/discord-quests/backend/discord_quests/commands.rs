//! The commands the page calls. Every one of them takes ids and switches, and
//! resolves everything else — the token, the URLs, the executables — on this
//! side. No command ever answers with the token.
use tauri::{AppHandle, State};
use super::client::DiscordApi;
use super::games::{self, GameList};
use super::ipc;
use super::models::*;
use super::runner::{self, Plan};
use super::settings;
use super::{DiscordQuestsState, cloud, explain, save_settings, state_of, unix_seconds, with_artwork};
/// The Discord client for the stored token, or a plain reason there is none.
fn api() -> Result<DiscordApi, String> {
    let token = settings::token().ok_or("No Discord token is set. Open Set up token first.")?;
    DiscordApi::new(token).map_err(|error| error.message)
}
/// The task ids this build cannot finish, so the page can say why.
fn unsupported() -> Vec<String> {
    TASKS
        .iter()
        .filter(|task| !QuestTask::from_raw(task).is_supported())
        .map(|task| (*task).to_string())
        .collect()
}
/// Everything the page reads once, before anything else.
#[tauri::command]
pub async fn discord_quests_status(app: AppHandle, state: State<'_, DiscordQuestsState>) -> Result<Status, String> {
    let state = state.inner().clone();
    Ok(Status {
        has_token: settings::has_token(),
        token_refused: state.is_refused(),
        token_backup: cloud::backup(&app),
        account: state.account(),
        presence: ipc::presence().await,
        settings: super::settings(),
        session: state.snapshot(),
        unsupported_tasks: unsupported(),
    })
}
/// The session alone, for a page that has just been opened mid-run.
#[tauri::command]
pub async fn discord_quests_session(state: State<'_, DiscordQuestsState>) -> Result<SessionSnapshot, String> {
    Ok(state.inner().snapshot())
}
/// Whether Discord's client is there and answers, for the header's pill.
#[tauri::command]
pub async fn discord_quests_presence() -> Result<Presence, String> {
    Ok(ipc::presence().await)
}
/// Checks the stored token against Discord and answers the account it belongs to.
#[tauri::command]
pub async fn discord_quests_account(
    state: State<'_, DiscordQuestsState>,
) -> Result<AccountInfo, String> {
    let state = state.inner().clone();
    let _credentials = state.lock_credentials().await;
    let account = match api()?.account().await {
        Ok(account) => account,
        Err(error) if error.unauthorized => {
            state.set_refused(true);
            return Err(super::REFUSED.into());
        }
        Err(error) => return Err(error.message),
    };
    state.set_refused(false);
    state.remember_account(Some(account.clone()));
    Ok(account)
}
/// Takes a pasted token, checks it with Discord first, and only then keeps it —
/// sealed with DPAPI.
#[tauri::command]
pub async fn discord_quests_set_token(
    app: AppHandle,
    state: State<'_, DiscordQuestsState>,
    token: String,
) -> Result<AccountInfo, String> {
    let state = state.inner().clone();
    let _credentials = state.lock_credentials().await;
    let token = settings::check_token(&token)?;
    let checked = DiscordApi::new(zeroize::Zeroizing::new(token.clone()))
        .map_err(|error| error.message)?
        .account()
        .await
        .map_err(|error| format!("Discord did not accept that token: {}", error.message))?;
    state.request_stop();
    settings::save_token(&token)?;
    cloud::connected();
    state.set_refused(false);
    state.remember_account(Some(checked.clone()));
    state.log(&app, LogLevel::Info, format!("Token accepted for @{}.", checked.username));
    state.emit_status(&app);
    // Auto-Pilot goes on where the old sign-in left it.
    super::start_pilot(&app);
    let log = state.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = cloud::send_token(&app).await {
            log.log(&app, LogLevel::Warn, format!("The copy for your MYLE account was not saved: {error}"));
        }
    });
    Ok(checked)
}
/// Forgets the token on this PC, and its copy in the account.
#[tauri::command]
pub async fn discord_quests_clear_token(app: AppHandle, state: State<'_, DiscordQuestsState>) -> Result<(), String> {
    let state = state.inner().clone();
    state.request_stop();
    let _credentials = state.lock_credentials().await;
    settings::remove_token()?;
    state.request_stop();
    state.set_refused(false);
    state.remember_account(None);
    state.log(&app, LogLevel::Info, "The Discord token was removed from this PC.");
    state.emit_status(&app);
    tauri::async_runtime::spawn(async move { cloud::token_forgotten(&app).await });
    Ok(())
}
/// What the cards need about each quest's game: its icon, and the program
/// Discord watches for. The downloadable list first, then the application
/// endpoint, asked once for all the ones it has nothing about.
pub(crate) async fn fill_details(api: &DiscordApi, quests: &mut [Quest], now: i64) {
    let mut game_list = GameList::default();
    fill_details_with(api, &mut game_list, quests, now).await;
}
pub(crate) async fn fill_details_with(
    api: &DiscordApi,
    game_list: &mut GameList,
    quests: &mut [Quest],
    now: i64,
) {
    game_list.ensure(api, now as u64).await;
    for quest in quests.iter_mut() {
        let icon = game_list.icon_for(&quest.application_id, &quest.game_name);
        if let Some(icon) = icon.clone() {
            quest.icon_url = Some(icon);
        }
        // A quest with no banner of its own gets the game's icon as its art.
        with_artwork(quest, game_list);
        if quest.icon_url.is_none() {
            quest.icon_url = quest.image_url.clone();
        }
        if quest.task.method() == QuestMethod::GameProcess {
            quest.executable = game_list
                .find(&quest.application_id, &quest.game_name)
                .and_then(games::pick_executable)
                .map(|executable| executable.name.clone());
        }
    }
    let missing: Vec<String> = quests
        .iter()
        .filter(|quest| {
            !quest.application_id.is_empty()
                && (quest.icon_url.is_none()
                    || (quest.executable.is_none() && quest.task.method() == QuestMethod::GameProcess))
        })
        .map(|quest| quest.application_id.clone())
        .collect();
    if missing.is_empty() {
        return;
    }
    let Ok(items) = api.applications_public(&missing).await else {
        return;
    };
    for item in items {
        let Some(game) = games::from_node(&item) else {
            continue;
        };
        let executable = games::pick_executable(&game).map(|executable| executable.name.clone());
        for quest in quests.iter_mut().filter(|quest| quest.application_id == game.id) {
            if quest.icon_url.is_none() {
                quest.icon_url = game.icon_url.clone();
            }
            if quest.image_url.is_none() {
                quest.image_url = game.icon_url.clone();
            }
            if quest.executable.is_none() && quest.task.method() == QuestMethod::GameProcess {
                quest.executable = executable.clone();
            }
        }
    }
}
/// Every quest Discord shows this account, with the artwork the cards need and
/// what Discord says about the account's own access.
#[tauri::command]
pub async fn discord_quests_quests(state: State<'_, DiscordQuestsState>) -> Result<QuestPage, String> {
    let api = api()?;
    let now = unix_seconds();
    let mut page = match api.quests(now).await {
        Ok(page) => page,
        Err(error) => return Err(explain(state.inner(), &api, error).await),
    };
    state.set_refused(false);
    // An account Discord is not offering quests to needs no 13 MB game list.
    if !page.quests.is_empty() {
        fill_details(&api, &mut page.quests, now).await;
    }
    Ok(page)
}
/// Accepts a quest, so Discord counts its progress at all.
#[tauri::command]
pub async fn discord_quests_enroll(
    app: AppHandle,
    state: State<'_, DiscordQuestsState>,
    quest_id: String,
) -> Result<(), String> {
    let state = state.inner().clone();
    api()?.accept(&quest_id).await.map_err(|error| error.message)?;
    state.log(&app, LogLevel::Info, format!("Quest {quest_id} accepted."));
    Ok(())
}
/// Starts a session on one quest, with Auto-Pilot as the page asked for it.
#[tauri::command]
pub async fn discord_quests_start(
    app: AppHandle,
    state: State<'_, DiscordQuestsState>,
    quest_id: String,
    auto_pilot: bool,
) -> Result<(), String> {
    let state = state.inner().clone();
    let generation = state.run_generation();
    if state.is_running() {
        return Err("A session is already running. Stop it first.".into());
    }
    let api = api()?;
    let now = unix_seconds();
    let page = api.quests(now).await.map_err(|error| error.message)?;
    let quest = page
        .quests
        .iter()
        .find(|quest| quest.id == quest_id)
        .cloned()
        .ok_or("Discord does not show that quest any more. Refresh the list.")?;
    if quest.claimed {
        return Err("That quest's reward was already claimed.".into());
    }
    if !quest.enrolled {
        return Err("Accept the quest first, then start it.".into());
    }
    if quest.is_expired(now) {
        return Err("That quest has expired.".into());
    }
    if !quest.task.is_supported() {
        return Err(format!("{} quests cannot be finished from a PC.", quest.task.label()));
    }
    let mut plan_quest = quest;
    fill_details(&api, std::slice::from_mut(&mut plan_quest), now).await;
    if !plan_quest.has_program() {
        return Err("Discord does not publish which program this game uses, so there is nothing to look for.".into());
    }
    let plan = Plan { quest: plan_quest, auto_pilot, settings: super::settings() };
    tauri::async_runtime::spawn(async move {
        runner::run(app, plan, generation).await;
    });
    Ok(())
}
/// Pauses or resumes what is running: no heartbeats go out while it is paused.
#[tauri::command]
pub async fn discord_quests_pause(
    app: AppHandle,
    state: State<'_, DiscordQuestsState>,
    paused: bool,
) -> Result<(), String> {
    let state = state.inner().clone();
    if let Some(flag) = state.paused_flag() {
        flag.store(paused, std::sync::atomic::Ordering::SeqCst);
        state.with_session(|session| session.set_paused(paused));
        state.emit_status(&app);
        state.log(
            &app,
            LogLevel::Info,
            if paused { "Paused: no heartbeats are being sent." } else { "Resumed." },
        );
        return Ok(());
    }
    Err("Nothing is running.".into())
}
/// Auto-Pilot by itself: accepting what the settings allow and running every
/// quest the account can finish, without a quest being chosen first.
#[tauri::command]
pub async fn discord_quests_auto_pilot(app: AppHandle, on: bool) -> Result<(), String> {
    let state = state_of(&app);
    let _settings = state.lock_settings();
    if !on {
        state.request_stop();
    }
    let mut settings = super::settings();
    settings.auto_pilot = on;
    let saved = save_settings(&settings)?;
    cloud::settings_changed(&app);
    state.with_session(|session| session.set_auto_pilot(saved.auto_pilot));
    if on {
        state.log(&app, LogLevel::Info, "Auto-Pilot on.");
        let handle = app.clone();
        let generation = state.run_generation();
        tauri::async_runtime::spawn(async move {
            runner::run_pilot(handle, generation).await;
        });
    } else {
        state.log(&app, LogLevel::Info, "Auto-Pilot off.");
    }
    state.emit_status(&app);
    Ok(())
}
/// Opens Discord at its own Quests page — where a reward's captcha is answered
/// and an activity is launched — and brings it forward. Answers whether the page
/// was opened in the app itself rather than the browser.
#[tauri::command]
pub async fn discord_quests_open_discord(app: AppHandle) -> Result<bool, String> {
    let state = state_of(&app);
    let in_app = ipc::open_quests_page();
    // The window takes a moment to appear or come back from another virtual
    // desktop before it can be brought forward.
    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
    ipc::focus_discord();
    state.log(
        &app,
        LogLevel::Info,
        if in_app {
            "Discord opened at its Quests page."
        } else {
            "Discord's Quests page opened in the browser."
        },
    );
    Ok(in_app)
}
/// Stops the session; the engine cleans up as it exits.
#[tauri::command]
pub async fn discord_quests_stop(app: AppHandle, state: State<'_, DiscordQuestsState>) -> Result<(), String> {
    let state = state.inner().clone();
    if state.is_running() {
        state.log(&app, LogLevel::Info, "Stopping…");
    }
    state.request_stop();
    Ok(())
}
/// Claims a reward. A captcha is answered as such, never worked around.
#[tauri::command]
pub async fn discord_quests_claim(
    app: AppHandle,
    state: State<'_, DiscordQuestsState>,
    quest_id: String,
) -> Result<ClaimOutcome, String> {
    let state = state.inner().clone();
    let outcome = api()?.claim(&quest_id).await.map_err(|error| error.message)?;
    state.log(
        &app,
        if outcome.claimed { LogLevel::Info } else { LogLevel::Warn },
        outcome.message.clone(),
    );
    Ok(outcome)
}
#[tauri::command]
pub async fn discord_quests_settings() -> Result<DbSettings, String> {
    Ok(super::settings())
}
#[tauri::command]
pub async fn discord_quests_set_settings(
    app: AppHandle,
    state: State<'_, DiscordQuestsState>,
    mut settings: DbSettings,
) -> Result<DbSettings, String> {
    let state = state.inner().clone();
    let _settings = state.lock_settings();
    // The dedicated command owns Auto-Pilot and cancellation. A stale settings form cannot re-enable it.
    settings.auto_pilot = super::settings().auto_pilot;
    let saved = save_settings(&settings)?;
    cloud::settings_changed(&app);
    state.emit_status(&app);
    Ok(saved)
}
/// The engine's record, newest last.
#[tauri::command]
pub async fn discord_quests_logs(state: State<'_, DiscordQuestsState>) -> Result<Vec<LogLine>, String> {
    Ok(state.inner().logs())
}
#[tauri::command]
pub async fn discord_quests_clear_logs(state: State<'_, DiscordQuestsState>) -> Result<(), String> {
    state.inner().clear_logs();
    super::clear_engine_log();
    Ok(())
}
/// Clears the downloaded game list and removes cached executables no session
/// has used for an hour. A running session's executable stays (Windows keeps
/// an in-use file locked); the rest are stale copies of older MYLE builds.
#[tauri::command]
pub async fn discord_quests_clear_cache(app: AppHandle, state: State<'_, DiscordQuestsState>) -> Result<u32, String> {
    let state = state.inner().clone();
    let folder = games::folder()?;
    let _directories = match super::spoof::lock_directories(&folder, false) {
        Ok(directories) => directories,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error.to_string()),
    };
    let removed = games::clear_cache(&folder).map_err(|error| error.to_string())?;
    let removed = removed + super::spoof::sweep_stale_cache();
    state.log(&app, LogLevel::Info, format!("{removed} cached file(s) removed."));
    Ok(removed)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_page_is_told_which_tasks_this_build_cannot_finish() {
        assert_eq!(
            unsupported(),
            vec![
                "PLAY_ACTIVITY".to_string(),
                "ACHIEVEMENT_IN_ACTIVITY".to_string(),
                "PLAY_ON_XBOX".to_string(),
                "PLAY_ON_PLAYSTATION".to_string()
            ]
        );
    }
}
