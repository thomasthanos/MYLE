//! What the page asks for. Every command here is refused for anyone but the owner (`account::owner`).
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State, Url, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::Notify;
use super::achievements::{AchievementList, AchievementTool, HelperTool, SetOutcome};
use super::badges::{BadgeGame, read_badges};
use super::community::{CommunityError, HttpCommunity};
use super::claim::{self, Claimed};
use super::engine::{Pressed, Started, Status};
use super::game_achievements::{self, GameAchievements};
use super::inventory::{self, InventoryItem, ListOutcome, ListRequest, Listing};
use super::library::{self, LibraryAnswer, LibraryGame, Saved};
use super::runner::{GameRunner, HelperSpawner, ProcessRunner};
use super::session::{self, Session};
use super::settings::{self, Settings};
use crate::apps::process::JobObject;
use crate::steam_helper::commands::SteamHelperState;
use crate::steam_helper::store::StoreApi;
/// How long the card and inventory lists are kept before Steam is asked again.
const DROPS_FRESH_SECS: u64 = 600;
/// The page asks every few seconds while it is visible. Keep it current across ticks.
const STATUS_WATCH: Duration = Duration::from_secs(120);
const LOGIN_LABEL: &str = "steam-login";
const REFRESH_LABEL: &str = "steam-refresh";
const LOGIN_PAGE: &str = "https://steamcommunity.com/login/home/?goto=";
const COMMUNITY: &str = "https://steamcommunity.com";
const STORE: &str = "https://store.steampowered.com";
/// How long the sign-in window waits: the owner may need their phone.
const SIGN_IN_SECONDS: u32 = 600;
/// How long the store is given to hand over its own cookie after signing in.
const STORE_SECONDS: u32 = 15;
/// How long a hidden page is given to renew an expired session.
const REFRESH_SECONDS: u32 = 20;
/// More achievements than any game has.
const MOST_ACHIEVEMENTS: usize = 10_000;
/// Steam's longest achievement name.
const LONGEST_NAME: usize = 128;
#[derive(Default)]
pub struct SteamAutomationState {
    /// `None` until loaded, then `Some(None)` until the owner signs in to Steam.
    session: Mutex<Option<Option<Session>>>,
    settings: Mutex<Option<Settings>>,
    status: Mutex<Status>,
    /// Empty until the first look at the saved switches.
    started: Mutex<Option<Started>>,
    manual: Mutex<BTreeSet<u32>>,
    drops: Mutex<Option<(u64, Vec<BadgeGame>)>>,
    inventory: Mutex<Option<(u64, Vec<InventoryItem>)>>,
    /// Assets listed by hand this session, so the same one is never sent twice.
    listed: Arc<tokio::sync::Mutex<HashSet<String>>>,
    /// One line to Steam for the engine and the page, so together they stay within its limits.
    community: OnceLock<Arc<HttpCommunity>>,
    generation: AtomicU64,
    rejected: AtomicBool,
    pressed: Mutex<Pressed>,
    library: Mutex<Option<Vec<LibraryGame>>>,
    poke: Notify,
    last_status_request: Mutex<Option<Instant>>,
    runner: OnceLock<Arc<ProcessRunner<HelperSpawner>>>,
    /// The engine's job for helpers, so the page's own helpers end with MYLE too.
    job: OnceLock<Arc<JobObject>>,
    /// Achievement lists the page read (or made old), for the engine's next tick.
    fresh_lists: Mutex<Vec<(u32, Option<AchievementList>)>>,
    /// One hidden renewal at a time (`refresh_session`): the page's requests and the engine
    /// may all hear "signed out" at once.
    refreshing: tokio::sync::Mutex<()>,
}
impl SteamAutomationState {
    pub(crate) fn session(&self) -> Option<Session> {
        let mut session = self.session.lock().unwrap_or_else(|p| p.into_inner());
        session.get_or_insert_with(|| folder().ok().and_then(|folder| session::load(&folder.join("session.bin")))).clone()
    }
    fn set_session(&self, new: Session) -> Result<(), String> {
        let folder = folder()?;
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        new.save(&folder.join("session.bin"))?;
        *self.session.lock().unwrap_or_else(|p| p.into_inner()) = Some(Some(new));
        self.note_new_session();
        self.wake();
        Ok(())
    }
    pub(crate) fn community(&self) -> Result<Arc<HttpCommunity>, String> {
        if let Some(community) = self.community.get() {
            return Ok(community.clone());
        }
        let community = Arc::new(HttpCommunity::new()?);
        Ok(self.community.get_or_init(|| community).clone())
    }
    /// The line to Steam, signed in as the owner.
    fn signed_in(&self) -> Result<(Arc<HttpCommunity>, Session), String> {
        let session = self.session().ok_or("Sign in to Steam first.")?;
        let community = self.community()?;
        community.set_session(Some(session.clone()));
        Ok((community, session))
    }
    /// Listed by hand or automatically, so neither lists what the other just did.
    pub(crate) fn listed(&self) -> Arc<tokio::sync::Mutex<HashSet<String>>> {
        self.listed.clone()
    }
    /// A page action was told the session is no good. The engine hears of it on its next look.
    fn note_refused(&self, error: &CommunityError) {
        if *error == CommunityError::SignedOut {
            self.rejected.store(true, Ordering::SeqCst);
            self.wake();
        }
    }
    pub(crate) fn take_rejected(&self) -> bool {
        self.rejected.swap(false, Ordering::SeqCst)
    }
    fn refused(&self, error: CommunityError) -> String {
        self.note_refused(&error);
        say(error)
    }
    pub(crate) fn take_pressed(&self) -> Pressed {
        std::mem::take(&mut *self.pressed.lock().unwrap_or_else(|p| p.into_inner()))
    }
    /// So a game just added shows up the next time the library is looked at.
    fn mark_library_old(&self) {
        let Ok(file) = folder().map(|folder| folder.join("library.json")) else {
            return;
        };
        if let Some(saved) = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            && let Ok(bytes) = serde_json::to_vec(&Saved { saved_at: 0, games: saved.games })
        {
            let _ = crate::game_saves::atomic::write(&file, &bytes);
        }
    }
    /// Goes up whenever a new session is saved, even one with the same cookies.
    pub(crate) fn session_generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
    fn note_new_session(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
    /// The saved library, for checking refunds without asking Steam.
    pub(crate) fn library_games(&self) -> Vec<LibraryGame> {
        let mut games = self.library.lock().unwrap_or_else(|p| p.into_inner());
        games
            .get_or_insert_with(|| {
                folder()
                    .ok()
                    .and_then(|folder| std::fs::read(folder.join("library.json")).ok())
                    .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
                    .map(|saved| saved.games)
                    .unwrap_or_default()
            })
            .clone()
    }
    /// Everything off while the file cannot be read: the safe state.
    pub(crate) fn settings(&self) -> Settings {
        self.saved_settings().unwrap_or_default()
    }
    /// What is saved. Nothing may be written over it before it was read.
    fn saved_settings(&self) -> Result<Settings, String> {
        let mut known = self.settings.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(settings) = known.as_ref() {
            return Ok(settings.clone());
        }
        let settings = settings::load(&folder()?.join("settings.json"))?;
        Ok(known.insert(settings).clone())
    }
    pub(crate) fn started(&self, settings: &Settings) -> Started {
        *self.started.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(|| Started::from_settings(settings))
    }
    pub(crate) fn manual(&self) -> Vec<u32> {
        self.manual.lock().unwrap_or_else(|p| p.into_inner()).iter().copied().collect()
    }
    pub(crate) fn paused(&self) -> bool {
        self.settings().paused
    }
    pub(crate) fn set_status(&self, status: Status) {
        *self.status.lock().unwrap_or_else(|p| p.into_inner()) = status;
    }
    pub(crate) fn status_is_watched(&self, now: Instant) -> bool {
        self.last_status_request.lock().unwrap_or_else(|p| p.into_inner())
            .is_some_and(|last| now.saturating_duration_since(last) < STATUS_WATCH)
    }
    fn observe_status(&self, now: Instant) {
        let mut last = self.last_status_request.lock().unwrap_or_else(|p| p.into_inner());
        if last.is_none_or(|last| now.saturating_duration_since(last) >= STATUS_WATCH) {
            self.wake();
        }
        *last = Some(last.map_or(now, |last| last.max(now)));
    }
    pub(crate) fn set_runner(&self, runner: Arc<ProcessRunner<HelperSpawner>>) {
        let _ = self.runner.set(runner);
    }
    pub(crate) fn set_job(&self, job: Arc<JobObject>) {
        let _ = self.job.set(job);
    }
    fn helper_tool(&self) -> Result<HelperTool, String> {
        let job = self.job.get().cloned().ok_or("Steam Automation is still starting. Try again in a moment.")?;
        Ok(HelperTool { job })
    }
    fn note_list(&self, appid: u32, list: Option<AchievementList>) {
        self.fresh_lists.lock().unwrap_or_else(|p| p.into_inner()).push((appid, list));
        self.wake();
    }
    pub(crate) fn take_fresh_lists(&self) -> Vec<(u32, Option<AchievementList>)> {
        std::mem::take(&mut *self.fresh_lists.lock().unwrap_or_else(|p| p.into_inner()))
    }
    pub(crate) async fn poked(&self) {
        self.poke.notified().await;
    }
    pub(crate) fn wake(&self) {
        self.poke.notify_one();
    }
    /// Whether MYLE itself keeps a game open now.
    pub(crate) fn is_idling(&self) -> bool {
        self.runner.get().is_some_and(|runner| !runner.running().is_empty())
    }
    /// Stops everything that acts on the account.
    pub(crate) fn stop_all(&self) {
        if let Some(runner) = self.runner.get() {
            runner.stop_all();
        }
    }
}
fn say(error: CommunityError) -> String {
    match error {
        CommunityError::SignedOut => "Your Steam sign-in has expired. Sign in again.".to_string(),
        CommunityError::Limited => "Steam is limiting requests right now. Try again in a minute.".to_string(),
        CommunityError::Other(reason) => reason,
    }
}
pub(crate) fn folder() -> Result<PathBuf, String> {
    crate::storage::local_item("steam-automation")
}
pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
#[tauri::command]
pub async fn steam_automation_status(state: State<'_, SteamAutomationState>) -> Result<Status, String> {
    state.observe_status(Instant::now());
    let account = tauri::async_runtime::spawn_blocking(super::steam_state::active_persona)
        .await
        .map_err(|error| error.to_string())?;
    let mut status = state.status.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if !status.ready {
        state.wake();
    }
    status.steam_account = account;
    Ok(status)
}
#[tauri::command(async)]
pub fn steam_automation_settings(state: State<'_, SteamAutomationState>) -> Settings {
    state.settings()
}
#[tauri::command(async)]
pub fn steam_automation_set_settings(state: State<'_, SteamAutomationState>, settings: Settings) -> Result<(), String> {
    state.saved_settings()?;
    settings::save(&folder()?.join("settings.json"), &settings)?;
    *state.settings.lock().unwrap_or_else(|p| p.into_inner()) = Some(settings);
    state.wake();
    Ok(())
}
#[tauri::command(async)]
pub fn steam_automation_pause(state: State<'_, SteamAutomationState>, paused: bool) -> Result<(), String> {
    let settings = Settings { paused, ..state.saved_settings()? };
    settings::save(&folder()?.join("settings.json"), &settings)?;
    *state.settings.lock().unwrap_or_else(|p| p.into_inner()) = Some(settings);
    state.wake();
    Ok(())
}
/// Starts or stops one feature for now. The automatic switches only decide what happens when MYLE opens.
#[tauri::command(async)]
pub fn steam_automation_set_started(state: State<'_, SteamAutomationState>, feature: String, on: bool) -> Result<(), String> {
    let settings = state.settings();
    let mut started = state.started(&settings);
    match feature.as_str() {
        "farm" => started.farm = on,
        "idle" => started.idle = on,
        "achievements" => started.achievements = on,
        _ => return Err("Unknown feature.".to_string()),
    }
    *state.started.lock().unwrap_or_else(|p| p.into_inner()) = Some(started);
    if on {
        state.pressed.lock().unwrap_or_else(|p| p.into_inner()).all = true;
    }
    state.wake();
    Ok(())
}
/// Idles one game by hand, or stops it.
#[tauri::command(async)]
pub fn steam_automation_idle_game(state: State<'_, SteamAutomationState>, appid: u32, on: bool) {
    let mut manual = state.manual.lock().unwrap_or_else(|p| p.into_inner());
    if on {
        manual.insert(appid);
        state.pressed.lock().unwrap_or_else(|p| p.into_inner()).games.push(appid);
    } else {
        manual.remove(&appid);
    }
    drop(manual);
    state.wake();
}
/// Stops everything that is running, by feature and by hand. The automatic switches stay as they are.
#[tauri::command(async)]
pub fn steam_automation_stop_all(state: State<'_, SteamAutomationState>) {
    *state.started.lock().unwrap_or_else(|p| p.into_inner()) = Some(Started::default());
    state.manual.lock().unwrap_or_else(|p| p.into_inner()).clear();
    state.stop_all();
    state.wake();
}
/// The games with card drops left, kept for a few minutes because each page takes seconds to read.
#[tauri::command]
pub async fn steam_automation_drops(app: AppHandle, state: State<'_, SteamAutomationState>, force: bool) -> Result<Vec<BadgeGame>, String> {
    let kept = state.drops.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if !force && let Some((_, games)) = kept.filter(|(read_at, _)| now().saturating_sub(*read_at) < DROPS_FRESH_SECS) {
        return Ok(games);
    }
    let games = renewing(&state, || refresh_session(&app), |community, session| async move {
        read_badges(&community, session.steam_id).await
    })
    .await?;
    *state.drops.lock().unwrap_or_else(|p| p.into_inner()) = Some((now(), games.clone()));
    Ok(games)
}
/// Everything in the Steam inventory, kept for a few minutes.
#[tauri::command]
pub async fn steam_automation_inventory(app: AppHandle, state: State<'_, SteamAutomationState>, force: bool) -> Result<Vec<InventoryItem>, String> {
    let kept = state.inventory.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if !force && let Some((_, items)) = kept.filter(|(read_at, _)| now().saturating_sub(*read_at) < DROPS_FRESH_SECS) {
        return Ok(items);
    }
    let items = renewing(&state, || refresh_session(&app), |community, session| async move {
        inventory::read_items(&community, session.steam_id).await
    })
    .await?;
    *state.inventory.lock().unwrap_or_else(|p| p.into_inner()) = Some((now(), items.clone()));
    Ok(items)
}
/// The cheapest price on the Market right now, in cents.
#[tauri::command]
pub async fn steam_automation_price(app: AppHandle, state: State<'_, SteamAutomationState>, hash_name: String) -> Result<Option<u32>, String> {
    let hash_name = &hash_name;
    renewing(&state, || refresh_session(&app), |community, _| async move {
        inventory::lowest_price(&community, hash_name).await
    })
    .await
}
/// Lists one item. The page sends them one at a time so it can show how far it has got.
#[tauri::command]
pub async fn steam_automation_list_item(app: AppHandle, state: State<'_, SteamAutomationState>, item: ListRequest) -> Result<ListOutcome, String> {
    let settings = state.settings();
    let locked: HashSet<String> = settings.locked_assets.iter().cloned().collect();
    let (item, locked, minimum, listed) = (&item, &locked, settings.minimum_cents, &state.listed);
    // A refused listing was never made, so trying it again after a renewal lists it once.
    renewing(&state, || refresh_session(&app), |community, session| async move {
        let mut listed = listed.lock().await;
        inventory::list_item(&community, &session, item, minimum, locked, &mut listed).await
    })
    .await
}
#[tauri::command]
pub async fn steam_automation_listings(app: AppHandle, state: State<'_, SteamAutomationState>) -> Result<Vec<Listing>, String> {
    renewing(&state, || refresh_session(&app), |community, _| async move { inventory::read_listings(&community).await }).await
}
#[tauri::command]
pub async fn steam_automation_remove_listing(app: AppHandle, state: State<'_, SteamAutomationState>, listing_id: String, asset_id: String) -> Result<(), String> {
    let (listing_id, asset_id, listed) = (&listing_id, &asset_id, &state.listed);
    renewing(&state, || refresh_session(&app), |community, session| async move {
        let mut listed = listed.lock().await;
        inventory::remove_listing(&community, &session, listing_id, asset_id, &mut listed).await
    })
    .await
}
/// Adds a game that is free to keep to the owner's account.
#[tauri::command]
pub async fn steam_automation_claim(app: AppHandle, state: State<'_, SteamAutomationState>, appid: u32) -> Result<Claimed, String> {
    let store = app.state::<SteamHelperState>().store()?;
    let (community, session) = state.signed_in()?;
    let mut claimed = claim::claim(&community, &*store, &session, appid).await;
    // A refused claim added nothing: renewed out of sight, it is asked once more.
    if claimed.as_ref().is_err_and(|reason| reason == library::SIGNED_OUT) && refresh_session(&app).await {
        let (community, session) = state.signed_in()?;
        claimed = claim::claim(&community, &*store, &session, appid).await;
    }
    match &claimed {
        Ok(_) => state.mark_library_old(),
        Err(reason) if reason == library::SIGNED_OUT => state.note_refused(&CommunityError::SignedOut),
        Err(_) => {}
    }
    claimed
}
/// One game's achievements: which are unlocked, from the Steam client on this PC, with Steam's
/// public descriptions, icons and how many players have each.
#[tauri::command]
pub async fn steam_automation_achievements(app: AppHandle, state: State<'_, SteamAutomationState>, appid: u32) -> Result<GameAchievements, String> {
    if appid == 0 {
        return Err("Choose a game first.".to_string());
    }
    let tool = state.helper_tool()?;
    let store = app.state::<SteamHelperState>().store()?;
    let url = game_achievements::details_url(appid);
    let (list, details) = tokio::join!(tool.list(appid), store.get(&url));
    let list = list?;
    let details = details.map(|body| game_achievements::parse_details(&body)).unwrap_or_default();
    state.note_list(appid, Some(list.clone()));
    Ok(GameAchievements { appid, described: !details.is_empty(), achievements: game_achievements::merge(appid, &list, &details) })
}
/// Unlocks or locks some of one game's achievements, stored by Steam at once.
#[tauri::command]
pub async fn steam_automation_set_achievements(state: State<'_, SteamAutomationState>, appid: u32, names: Vec<String>, unlock: bool) -> Result<SetOutcome, String> {
    let fine = |name: &String| !name.is_empty() && name.len() <= LONGEST_NAME && !name.contains('\0');
    if appid == 0 || names.is_empty() || names.len() > MOST_ACHIEVEMENTS || !names.iter().all(fine) {
        return Err("Those achievements cannot be changed.".to_string());
    }
    let tool = state.helper_tool()?;
    let outcome = tool.set(appid, &names, unlock).await;
    // Whatever happened, the engine's copy of this game's list may be wrong now.
    state.note_list(appid, None);
    outcome
}
/// The owner's games, from a saved copy while it is a day old or less unless `force` asks again.
#[tauri::command]
pub async fn steam_automation_library(app: AppHandle, state: State<'_, SteamAutomationState>, force: bool) -> Result<LibraryAnswer, String> {
    let folder = folder()?;
    let file = folder.join("library.json");
    let saved: Option<Saved> = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    if !force && let Some(saved) = saved.as_ref().filter(|saved| saved.is_fresh(now())) {
        return Ok(LibraryAnswer { games: saved.games.clone(), saved_at: saved.saved_at, problem: None });
    }
    let store = app.state::<SteamHelperState>().store()?;
    let fetch = || async {
        let (community, session) = state.signed_in()?;
        library::fetch(&community, &*store, session.steam_id).await
    };
    let mut fetched = fetch().await;
    // Renewed out of sight, the library is asked for once more before "sign in again".
    if fetched.as_ref().is_err_and(|reason| reason == library::SIGNED_OUT) && refresh_session(&app).await {
        fetched = fetch().await;
    }
    if fetched.as_ref().is_err_and(|reason| reason == library::SIGNED_OUT) {
        state.note_refused(&CommunityError::SignedOut);
    }
    let answer = library::settle(saved, fetched, now())?;
    if answer.problem.is_none() {
        *state.library.lock().unwrap_or_else(|p| p.into_inner()) = Some(answer.games.clone());
        let bytes = serde_json::to_vec(&Saved { saved_at: answer.saved_at, games: answer.games.clone() }).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let _ = crate::game_saves::atomic::write(&file, &bytes);
    }
    Ok(answer)
}
/// Whether the sign-in window can close. Cookies from before do not count until Steam has
/// shown it accepts them by moving off its login page.
fn sign_in_done(found: &Session, before: Option<&Session>, left_login_page: bool) -> bool {
    left_login_page || before.is_none_or(|before| before.steam_login_secure != found.steam_login_secure)
}
fn left_login_page(url: &Url) -> bool {
    is_steam_site(url) && !url.path().starts_with("/login")
}
fn is_steam_site(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        ["steamcommunity.com", "steampowered.com"]
            .iter()
            .any(|site| host == *site || host.ends_with(&format!(".{site}")))
    })
}
fn cookies(window: &tauri::WebviewWindow, site: &Url) -> Vec<(String, String)> {
    window
        .cookies_for_url(site.clone())
        .unwrap_or_default()
        .iter()
        .map(|cookie| (cookie.name().to_string(), cookie.value().to_string()))
        .collect()
}
/// Opens Steam's own login page in a window with no access to MYLE, and waits for the owner to
/// finish. MYLE never sees what is typed there, only the cookies Steam sets afterwards.
#[tauri::command]
pub async fn steam_automation_sign_in(app: AppHandle, state: State<'_, SteamAutomationState>) -> Result<(), String> {
    if let Some(open) = app.get_webview_window(LOGIN_LABEL) {
        let _ = open.set_focus();
        return Ok(());
    }
    let page: Url = LOGIN_PAGE.parse().map_err(|_| "Bad sign-in address.".to_string())?;
    let community: Url = COMMUNITY.parse().map_err(|_| "Bad address.".to_string())?;
    let store: Url = STORE.parse().map_err(|_| "Bad address.".to_string())?;
    let before = state.session();
    let window = WebviewWindowBuilder::new(&app, LOGIN_LABEL, WebviewUrl::External(page))
        .title("Sign in to Steam")
        .inner_size(520.0, 760.0)
        .data_directory(folder()?.join("webview-steam"))
        .on_navigation(is_steam_site)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = crate::webview_policy::harden(&window);
    for _ in 0..SIGN_IN_SECONDS {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if app.get_webview_window(LOGIN_LABEL).is_none() {
            return Err("The sign-in window was closed.".to_string());
        }
        let left = window.url().is_ok_and(|url| left_login_page(&url));
        let Some(signed_in) = session::from_cookies(&cookies(&window, &community)).filter(|found| sign_in_done(found, before.as_ref(), left)) else {
            continue;
        };
        let _ = window.navigate(store.clone());
        let mut with_store = signed_in.clone();
        for _ in 0..STORE_SECONDS {
            tokio::time::sleep(Duration::from_secs(1)).await;
            with_store = signed_in.clone().with_store_cookies(&cookies(&window, &store));
            if with_store.store_cookie_header().is_some() {
                break;
            }
        }
        state.set_session(with_store.keeping_store_cookie_of(before.as_ref()))?;
        let _ = window.close();
        return Ok(());
    }
    let _ = window.close();
    Err("Signing in took too long.".to_string())
}
/// The owner's own profile: where `/my/` ends only for someone Steam accepts as signed in.
fn shows_own_profile(url: &Url) -> bool {
    url.host_str().is_some_and(|host| host == "steamcommunity.com" || host.ends_with(".steamcommunity.com"))
        && (url.path().starts_with("/profiles/") || url.path().starts_with("/id/"))
}
/// Loads the owner's Steam Community page once, hidden, in the signed-in profile, which renews an
/// expired session if Steam still remembers the owner, as signing in again would. `true` when the
/// session works now: renewed and saved, or taken by Steam as it was (a refusal that was only
/// Steam's moment, not an ended session).
pub(crate) async fn refresh_session(app: &AppHandle) -> bool {
    let (Ok(community), Ok(own_page), Ok(store), Ok(folder)) =
        (COMMUNITY.parse::<Url>(), format!("{COMMUNITY}/my/").parse::<Url>(), STORE.parse::<Url>(), folder())
    else {
        return false;
    };
    let state = app.state::<SteamAutomationState>();
    let seen = state.session_generation();
    let _one_at_a_time = state.refreshing.lock().await;
    // Renewed while this one waited its turn.
    if state.session_generation() != seen {
        return true;
    }
    if app.get_webview_window(LOGIN_LABEL).is_some() || app.get_webview_window(REFRESH_LABEL).is_some() {
        return false;
    }
    let before = state.session();
    let Ok(window) = WebviewWindowBuilder::new(app, REFRESH_LABEL, WebviewUrl::External(own_page))
        .visible(false)
        .data_directory(folder.join("webview-steam"))
        .on_navigation(is_steam_site)
        .build()
    else {
        return false;
    };
    let mut found = None;
    let mut accepted = false;
    for _ in 0..REFRESH_SECONDS {
        tokio::time::sleep(Duration::from_secs(1)).await;
        accepted = window.url().is_ok_and(|url| shows_own_profile(&url));
        let Some(cookies) = session::from_cookies(&cookies(&window, &community)) else {
            continue;
        };
        let renewed = before.as_ref().is_none_or(|before| before.steam_login_secure != cookies.steam_login_secure);
        found = Some(cookies);
        if renewed || accepted {
            break;
        }
    }
    let Some(found) = found else {
        let _ = window.close();
        return false;
    };
    // The store keeps its own sign-in, which only renews when the store itself is visited.
    let _ = window.navigate(store.clone());
    let mut renewed = found.clone();
    for _ in 0..STORE_SECONDS {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let candidate = found.clone().with_store_cookies(&cookies(&window, &store));
        if candidate.store_cookie_header().is_some() {
            let changed = before.as_ref().is_none_or(|before| before.store_cookie_header() != candidate.store_cookie_header());
            renewed = candidate;
            if changed {
                break;
            }
        }
    }
    let _ = window.close();
    let renewed = renewed.keeping_store_cookie_of(before.as_ref());
    if Some(&renewed) != before.as_ref() {
        return state.set_session(renewed).is_ok();
    }
    accepted
}
/// Runs one of the page's requests on the signed-in line to Steam. When Steam says the session is
/// over, it is renewed once out of sight (`renew`: `refresh_session`) and the request tried again;
/// only a session that cannot be renewed asks the owner to sign in.
async fn renewing<T, Renewed, Answer>(
    state: &SteamAutomationState,
    renew: impl FnOnce() -> Renewed,
    request: impl Fn(Arc<HttpCommunity>, Session) -> Answer,
) -> Result<T, String>
where
    Renewed: std::future::Future<Output = bool>,
    Answer: std::future::Future<Output = Result<T, CommunityError>>,
{
    let (community, session) = state.signed_in()?;
    match request(community, session).await {
        Err(CommunityError::SignedOut) if renew().await => {
            let (community, session) = state.signed_in()?;
            request(community, session).await.map_err(|error| state.refused(error))
        }
        result => result.map_err(|error| state.refused(error)),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::steam_automation::session::from_cookies;
    fn session(token: &str) -> Session {
        from_cookies(&[("steamLoginSecure".to_string(), format!("76561198000000001%7C%7C{token}")), ("sessionid".to_string(), "s".to_string())]).unwrap()
    }
    #[test]
    fn the_cookies_that_were_already_there_do_not_finish_signing_in() {
        assert!(!sign_in_done(&session("old"), Some(&session("old")), false));
    }
    #[test]
    fn new_cookies_finish_signing_in() {
        assert!(sign_in_done(&session("new"), Some(&session("old")), false));
        assert!(sign_in_done(&session("new"), None, false));
    }
    #[test]
    fn steam_moving_off_its_login_page_accepts_the_same_cookies() {
        assert!(sign_in_done(&session("old"), Some(&session("old")), true));
    }
    #[test]
    fn only_a_steam_page_past_the_login_counts_as_having_left_it() {
        let page = |address: &str| left_login_page(&address.parse().unwrap());
        assert!(!page("about:blank"), "the window has not loaded anything yet");
        assert!(!page("https://steamcommunity.com/login/home/?goto="));
        assert!(page("https://steamcommunity.com/id/someone"));
        assert!(page("https://store.steampowered.com/"));
    }
    #[test]
    fn a_session_a_page_action_found_rejected_asks_for_sign_in() {
        let state = SteamAutomationState::default();
        assert!(!state.take_rejected());
        state.note_refused(&CommunityError::Limited);
        assert!(!state.take_rejected());
        state.note_refused(&CommunityError::SignedOut);
        assert!(state.take_rejected());
        assert!(!state.take_rejected(), "once told is enough");
    }
    #[test]
    fn every_saved_session_counts_as_new() {
        let state = SteamAutomationState::default();
        state.note_new_session();
        state.note_new_session();
        assert_eq!(state.session_generation(), 2);
    }
    #[test]
    fn status_requests_wake_a_parked_engine_and_extend_the_watch() {
        use futures_util::FutureExt;
        let state = SteamAutomationState::default();
        let start = Instant::now();
        assert!(!state.status_is_watched(start));

        state.observe_status(start);
        assert!(state.status_is_watched(start));
        assert!(state.poked().now_or_never().is_some());

        state.observe_status(start + Duration::from_secs(60));
        assert!(state.status_is_watched(start + Duration::from_secs(150)));
        assert!(state.poked().now_or_never().is_none());

        let reopened = start + Duration::from_secs(181);
        assert!(!state.status_is_watched(reopened));
        state.observe_status(reopened);
        assert!(state.status_is_watched(reopened));
        assert!(state.poked().now_or_never().is_some());
    }
    #[test]
    fn only_the_owners_profile_means_steam_took_the_session() {
        let accepted = |url: &str| shows_own_profile(&url.parse().unwrap());
        assert!(accepted("https://steamcommunity.com/profiles/76561198000000001/"));
        assert!(accepted("https://steamcommunity.com/id/someone/"));
        assert!(!accepted("https://steamcommunity.com/my/"), "not there yet");
        assert!(!accepted("https://steamcommunity.com/login/home/?goto=my"));
        assert!(!accepted("https://evil.example/profiles/1/"));
    }
    /// A state already signed in, so nothing is read from this PC's saved session.
    fn signed_in_state() -> SteamAutomationState {
        let state = SteamAutomationState::default();
        *state.session.lock().unwrap() = Some(Some(session("t")));
        state
    }
    #[tokio::test]
    async fn a_refused_request_is_renewed_out_of_sight_and_asked_again() {
        use std::sync::atomic::AtomicU32;
        let state = signed_in_state();
        let (asked, renewed) = (AtomicU32::new(0), AtomicU32::new(0));
        let answer = renewing(
            &state,
            || async { renewed.fetch_add(1, Ordering::SeqCst); true },
            |_, _| async { if asked.fetch_add(1, Ordering::SeqCst) == 0 { Err(CommunityError::SignedOut) } else { Ok(7) } },
        )
        .await;
        assert_eq!(answer, Ok(7));
        assert_eq!((asked.into_inner(), renewed.into_inner()), (2, 1));
        assert!(!state.take_rejected(), "nothing to tell the engine");
    }
    #[tokio::test]
    async fn only_a_session_that_cannot_be_renewed_asks_to_sign_in() {
        let state = signed_in_state();
        let answer: Result<(), String> = renewing(&state, || async { false }, |_, _| async { Err(CommunityError::SignedOut) }).await;
        assert_eq!(answer, Err("Your Steam sign-in has expired. Sign in again.".to_string()));
        assert!(state.take_rejected());
    }
    #[tokio::test]
    async fn other_answers_never_renew() {
        use std::sync::atomic::AtomicU32;
        let state = signed_in_state();
        let renewed = AtomicU32::new(0);
        let renew = || async { renewed.fetch_add(1, Ordering::SeqCst); true };
        let limited: Result<(), String> = renewing(&state, renew, |_, _| async { Err(CommunityError::Limited) }).await;
        assert!(limited.unwrap_err().contains("limiting"));
        let fine = renewing(&state, || async { renewed.fetch_add(1, Ordering::SeqCst); true }, |_, _| async { Ok(1) }).await;
        assert_eq!(fine, Ok(1));
        assert_eq!(renewed.into_inner(), 0);
    }
}
