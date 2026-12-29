// ! What a scheduled backup leaves on the screen: a small window of MYLE's ! own at the bottom right, over every other window, with a chime. The ! headless backup starts `MYLE.exe --game-saves-notice=<data>`, a run of ! the app with only this window, which exits when it closes. Clicking it ! opens MYLE at Game Saves.
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use tauri::{App, WebviewUrl, WebviewWindowBuilder};
use crate::steam_helper::watcher::FreeNews;
const FLAG: &str = "--game-saves-notice=";
/// Starts MYLE at Game Saves; a running MYLE is told to go there.
pub const OPEN_FLAG: &str = "--open-game-saves";
/// The same, for Steam Game Helper.
pub const OPEN_STEAM_HELPER_FLAG: &str = "--open-steam-helper";
/// The same, for the Discord Quests page.
pub const OPEN_DISCORD_QUESTS_FLAG: &str = "--open-discord-quests";
/// The same, for AI Subtitle Translator.
pub const OPEN_SUBTITLES_FLAG: &str = "--open-subtitle-translator";
pub const LABEL: &str = "game-saves-notice";
/// The card (400 × 144) and the room its shadow needs around it, which is also its distance from
/// the work area's edges (above the taskbar). The same numbers as in `Notice.svelte`.
const WIDTH: f64 = 440.0;
const HEIGHT: f64 = 184.0;
/// Names a notice carries; the rest are only counted.
const MAX_TITLES: usize = 3;
const DETACHED_PROCESS: u32 = 0x0000_0008;
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NoticeKind {
    BackedUp,
    NothingNew,
    Failed,
    FreeOnSteam,
    QuestDone,
    /// Discord ended the sign-in Auto-Pilot was using.
    QuestSignedOut,
    /// AI Subtitle Translator has finished a video, or could not.
    VideoReady,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub kind: NoticeKind,
    /// Games backed up.
    pub games: u64,
    /// The first few of them by name.
    #[serde(default)]
    pub titles: Vec<String>,
    /// Games that could not be.
    pub failed: Vec<String>,
    /// Why nothing could be backed up at all.
    pub error: Option<String>,
    /// Unix seconds.
    pub at: u64,
    /// What became free, for a Steam Game Helper notice.
    #[serde(default)]
    pub offer: Option<FreeNews>,
    /// The game whose quest finished when the notice is about one quest.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub quest_count: usize,
}
/// What a scheduled run backed up.
#[derive(Clone, Debug, Default)]
pub struct Backed {
    pub games: u64,
    pub titles: Vec<String>,
    pub failed: Vec<String>,
}
impl Notice {
    fn new(kind: NoticeKind, at: u64) -> Self {
        Self {
            kind,
            games: 0,
            titles: Vec::new(),
            failed: Vec::new(),
            error: None,
            at,
            offer: None,
            title: None,
            quest_count: 0,
        }
    }
    /// From a scheduled run's outcome: games backed up and games that failed,
    /// or why it could not run.
    pub fn from_result(result: &Result<Backed, String>, at: u64) -> Self {
        match result {
            Ok(backed) => {
                let kind = if !backed.failed.is_empty() {
                    NoticeKind::Failed
                } else if backed.games > 0 {
                    NoticeKind::BackedUp
                } else {
                    NoticeKind::NothingNew
                };
                Self {
                    games: backed.games,
                    titles: backed.titles.iter().take(MAX_TITLES).cloned().collect(),
                    failed: backed.failed.clone(),
                    ..Self::new(kind, at)
                }
            }
            Err(error) => Self { error: Some(error.clone()), ..Self::new(NoticeKind::Failed, at) },
        }
    }
    /// A game has just become free on Steam.
    pub fn free_on_steam(news: FreeNews, at: u64) -> Self {
        Self { offer: Some(news), ..Self::new(NoticeKind::FreeOnSteam, at) }
    }
    /// One notice for the quests that finished during a Discord Quests session.
    // Used by Discord Quests (shelved/discord-quests); kept for when it returns.
    #[allow(dead_code)]
    pub fn quests_done(games: &[String], at: u64) -> Option<Self> {
        let first = games.first()?;
        Some(Self {
            title: (games.len() == 1).then(|| first.clone()),
            quest_count: games.len(),
            ..Self::new(NoticeKind::QuestDone, at)
        })
    }
    #[allow(dead_code)]
    pub fn quests_signed_out(at: u64) -> Self {
        Self::new(NoticeKind::QuestSignedOut, at)
    }
    /// A long work on a video, or on a folder of them, is over.
    pub fn video(name: &str, result: Result<String, String>, at: u64) -> Self {
        let name = name.chars().take(80).collect();
        Self { title: Some(name), error: result.err().map(|error| error.chars().take(200).collect()), ..Self::new(NoticeKind::VideoReady, at) }
    }
    fn encode(&self) -> Option<String> {
        serde_json::to_vec(self).ok().map(|json| URL_SAFE_NO_PAD.encode(json))
    }
    fn decode(data: &str) -> Option<Self> {
        let json = URL_SAFE_NO_PAD.decode(data).ok()?;
        serde_json::from_slice(&json).ok()
    }
}
/// Marks that MYLE is on its Navy theme. The notice has a web view profile of its own, so it cannot
/// read the main window's settings; this stands next to that profile.
fn navy_marker() -> Option<PathBuf> {
    crate::storage::local_item("webview-notice").ok().map(|folder| folder.join("navy"))
}
/// The theme MYLE is on, for what is drawn outside its window: "navy" or "dark".
pub fn theme() -> &'static str {
    if navy_marker().is_some_and(|marker| marker.exists()) { "navy" } else { "dark" }
}
/// The main window's theme, for the notices to come.
#[tauri::command(async)]
pub fn set_notice_theme(navy: bool) {
    let Some(marker) = navy_marker() else { return };
    if navy {
        let _ = marker.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(marker, []);
    } else {
        let _ = std::fs::remove_file(marker);
    }
}
/// What the notice page shows, and in which theme.
#[derive(Serialize)]
pub struct NoticePage {
    #[serde(flatten)]
    notice: Notice,
    navy: bool,
}
impl NoticePage {
    pub fn of(notice: &Notice) -> Self {
        Self { notice: notice.clone(), navy: theme() == "navy" }
    }
}
/// Puts the notice on the screen from the headless backup. It never holds
/// the backup up, and a notice that cannot start is simply not shown.
pub fn show(notice: &Notice) {
    let (Ok(exe), Some(data)) = (std::env::current_exe(), notice.encode()) else {
        return;
    };
    let _ = Command::new(exe)
        .arg(format!("{FLAG}{data}"))
        .creation_flags(DETACHED_PROCESS)
        .spawn();
}
/// The notice this run was started to show, if any.
pub fn from_args() -> Option<Notice> {
    // `args()` would panic on an argument that is not valid Unicode.
    std::env::args_os().find_map(|arg| arg.to_str()?.strip_prefix(FLAG).and_then(Notice::decode))
}
/// The notice's window: bottom right of the main screen's work area, on
/// top, out of the taskbar, and without taking the focus from what the user
/// is doing. The page slides itself in once it has loaded.
pub fn create_window(app: &App) -> tauri::Result<()> {
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("notice.html".into()))
        .title("MYLE")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .devtools(cfg!(debug_assertions))
        .background_color(tauri::window::Color(0, 0, 0, 0));
    if let Ok(dir) = crate::storage::local_item("webview-notice") {
        // Its own profile: the main window's may be open with other options.
        builder = builder.data_directory(dir);
    }
    if let Some(monitor) = app.primary_monitor()? {
        let scale = monitor.scale_factor();
        let work = monitor.work_area();
        let right = f64::from(work.position.x) / scale + f64::from(work.size.width) / scale;
        let bottom = f64::from(work.position.y) / scale + f64::from(work.size.height) / scale;
        builder = builder.position(right - WIDTH, bottom - HEIGHT);
    }
    let window = builder.build()?;
    crate::webview_policy::harden(&window)?;
    Ok(())
}
/// The flag that opens the page a notice of this kind is about.
pub fn open_flag_for(kind: NoticeKind) -> &'static str {
    match kind {
        NoticeKind::FreeOnSteam => OPEN_STEAM_HELPER_FLAG,
        NoticeKind::QuestDone | NoticeKind::QuestSignedOut => OPEN_DISCORD_QUESTS_FLAG,
        NoticeKind::VideoReady => OPEN_SUBTITLES_FLAG,
        NoticeKind::BackedUp | NoticeKind::NothingNew | NoticeKind::Failed => OPEN_FLAG,
    }
}
/// Opens MYLE at the notice's page: a running MYLE is focused and goes there.
pub fn open_page(kind: NoticeKind) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(&exe)
            .arg(open_flag_for(kind))
            .current_dir(exe.parent().unwrap_or(&exe))
            .creation_flags(DETACHED_PROCESS)
            .spawn();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn backed(games: u64, failed: &[&str]) -> Backed {
        Backed { games, titles: Vec::new(), failed: failed.iter().map(|name| (*name).to_string()).collect() }
    }
    #[test]
    fn a_notice_names_only_the_first_few_games() {
        let titles = ["A", "B", "C", "D"].map(String::from).to_vec();
        let notice = Notice::from_result(&Ok(Backed { games: 4, titles, failed: Vec::new() }), 0);
        assert_eq!((notice.games, notice.titles), (4, vec!["A".to_string(), "B".into(), "C".into()]));
    }
    #[test]
    fn the_page_gets_the_notice_and_the_theme_side_by_side() {
        let page = NoticePage { notice: Notice::new(NoticeKind::BackedUp, 5), navy: true };
        let json = serde_json::to_value(page).unwrap();
        assert_eq!((json["kind"].as_str(), json["navy"].as_bool()), (Some("backedUp"), Some(true)));
    }
    #[test]
    fn a_notice_survives_the_command_line() {
        let notice = Notice::from_result(&Ok(backed(3, &["Hades \"II\""])), 1_790_000_000);
        assert_eq!(notice.kind, NoticeKind::Failed);
        let data = notice.encode().unwrap();
        assert!(data.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_eq!(Notice::decode(&data), Some(notice));
        assert_eq!(Notice::decode("not base64!"), None);
    }
    #[test]
    fn a_free_game_notice_survives_the_command_line() {
        let news = FreeNews { game: "Hades \"II\"".into(), ends_at: Some(1_794_247_200), more: 2, label: "Free to keep".into(), cover: None };
        let notice = Notice::free_on_steam(news.clone(), 1_790_000_000);
        assert_eq!(notice.kind, NoticeKind::FreeOnSteam);
        assert_eq!(notice.offer.as_ref(), Some(&news));
        let data = notice.encode().unwrap();
        assert_eq!(Notice::decode(&data), Some(notice));
    }
    #[test]
    fn an_older_notice_without_an_offer_still_reads() {
        let older = r#"{"kind":"backedUp","games":1,"failed":[],"error":null,"at":5}"#;
        let notice: Notice = serde_json::from_str(older).unwrap();
        assert_eq!((notice.kind, notice.offer), (NoticeKind::BackedUp, None));
    }
    #[test]
    fn the_click_goes_to_the_right_page() {
        assert_eq!(open_flag_for(NoticeKind::FreeOnSteam), "--open-steam-helper");
        assert_eq!(open_flag_for(NoticeKind::QuestDone), "--open-discord-quests");
        assert_eq!(open_flag_for(Notice::quests_signed_out(5).kind), "--open-discord-quests");
        assert_eq!(open_flag_for(NoticeKind::BackedUp), "--open-game-saves");
        assert_eq!(open_flag_for(NoticeKind::Failed), "--open-game-saves");
    }
    #[test]
    fn a_finished_discord_quest_notice_names_the_game_and_survives_the_command_line() {
        let notice = Notice::quests_done(&["Hades \"II\"".into()], 1_790_000_000).unwrap();
        assert_eq!(notice.kind, NoticeKind::QuestDone);
        assert_eq!(notice.title.as_deref(), Some("Hades \"II\""));
        assert_eq!(notice.quest_count, 1);
        let data = notice.encode().unwrap();
        assert_eq!(Notice::decode(&data), Some(notice));
        // Notices written before these fields existed still read.
        let older = r#"{"kind":"freeOnSteam","games":0,"failed":[],"error":null,"at":5,"offer":null}"#;
        let older = serde_json::from_str::<Notice>(older).unwrap();
        assert_eq!((older.title, older.quest_count), (None, 0));
        let legacy_quest = r#"{"kind":"questDone","games":0,"failed":[],"error":null,"at":5,"title":"Hades II"}"#;
        let legacy_quest = serde_json::from_str::<Notice>(legacy_quest).unwrap();
        assert_eq!((legacy_quest.title.as_deref(), legacy_quest.quest_count), (Some("Hades II"), 0));
    }
    #[test]
    fn a_session_can_send_one_notice_for_multiple_finished_quests() {
        let at = 1_790_000_000;
        assert!(Notice::quests_done(&[], at).is_none());
        let notice = Notice::quests_done(&["First game".into(), "Second game".into(), "Third game".into()], at).unwrap();
        assert_eq!(notice.kind, NoticeKind::QuestDone);
        assert_eq!(notice.quest_count, 3);
        assert!(notice.title.is_none());
        assert_eq!(Notice::decode(&notice.encode().unwrap()), Some(notice));
    }
    #[test]
    fn what_a_scheduled_run_says() {
        assert_eq!(Notice::from_result(&Ok(backed(2, &[])), 0).kind, NoticeKind::BackedUp);
        assert_eq!(Notice::from_result(&Ok(backed(0, &[])), 0).kind, NoticeKind::NothingNew);
        let failed = Notice::from_result(&Err("G:\\ is not connected".into()), 0);
        assert_eq!((failed.kind, failed.error.as_deref()), (NoticeKind::Failed, Some("G:\\ is not connected")));
    }
}
