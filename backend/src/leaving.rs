//! The question before MYLE goes while it is still working: its window is
//! closed, it is quit from the icon next to the clock, or it restarts for an
//! update. What would be cut short is named, and the user decides. Work that
//! only looks (a scan, a comparison) is not worth a question.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Why {
    Close,
    Update,
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    /// MYLE stays as it is.
    Stay,
    /// It goes on by itself, and closes (or restarts) when it is done.
    WhenDone,
    /// Stop everything and close.
    Now,
}
#[derive(Clone, Serialize)]
struct Question {
    why: Why,
    work: Vec<String>,
}
/// The question on screen.
static ASKED: Mutex<Option<Why>> = Mutex::new(None);
/// The page has drawn it.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Every "when it is done" has its own number: a later answer ends an earlier wait.
static WAIT: AtomicU64 = AtomicU64::new(0);

/// What is running that would be lost or left half done.
pub(crate) fn work(app: &AppHandle) -> Vec<String> {
    use crate::github_releases::GithubReleasesState;
    let mut work = app.state::<crate::apps::Jobs>().running();
    work.extend(crate::maintenance::running_title(&app.state::<crate::maintenance::Running>()));
    work.extend(app.state::<crate::game_saves::GameSavesState>().work());
    work.extend(app.state::<crate::project_backups::ProjectBackupsState>().work());
    work.extend(app.state::<GithubReleasesState>().work());
    work.extend(app.state::<crate::subtitle_translator::SubtitleTranslator>().work());
    work.dedup();
    work
}

/// Whether MYLE may go now. If not, its page asks, and the answer comes back
/// through `leaving_answer`.
pub(crate) fn may_go(app: &AppHandle, why: Why) -> bool {
    let work = work(app);
    if work.is_empty() {
        return true;
    }
    *ASKED.lock().unwrap_or_else(|p| p.into_inner()) = Some(why);
    SHOWN.store(false, Ordering::SeqCst);
    crate::tray::show_window(app);
    let _ = app.emit_to("main", "myle-leaving", Question { why, work: work.clone() });
    // A page that does not answer must not keep the window from closing.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        if SHOWN.load(Ordering::SeqCst) || ASKED.lock().unwrap_or_else(|p| p.into_inner()).take().is_none() || why != Why::Close {
            return;
        }
        let text = format!("This stops if MYLE closes now:\n\n{}\n\nClose it anyway?", work.join("\n"));
        if crate::message_box::ask("MYLE is still working", &text) {
            app.exit(0);
        }
    });
    false
}
/// The question is on screen.
#[tauri::command]
pub fn leaving_shown() {
    SHOWN.store(true, Ordering::SeqCst);
}
#[tauri::command]
pub fn leaving_answer(app: AppHandle, answer: Answer) {
    let Some(why) = ASKED.lock().unwrap_or_else(|p| p.into_inner()).take() else { return };
    let mine = WAIT.fetch_add(1, Ordering::SeqCst) + 1;
    match (answer, why) {
        (Answer::Stay, _) => {}
        // `RunEvent::Exit` stops what runs, each in its own way.
        (Answer::Now, Why::Close) => app.exit(0),
        (Answer::Now | Answer::WhenDone, Why::Update) => {
            tauri::async_runtime::spawn(async move {
                let waits = work(&app);
                crate::updater::install_when_free(&app, waits, free(&app)).await;
            });
        }
        (Answer::WhenDone, Why::Close) => {
            hide(&app);
            tauri::async_runtime::spawn(async move {
                free(&app).await;
                // Opened again, or asked something else, meanwhile: it stays.
                let hidden = app.get_webview_window("main").is_none_or(|main| !main.is_visible().unwrap_or(false));
                if WAIT.load(Ordering::SeqCst) == mine && hidden {
                    app.exit(0);
                }
            });
        }
    }
}
/// Out of sight, next to the clock, as when MYLE keeps running there.
fn hide(app: &AppHandle) {
    let _ = crate::tray::ensure(app);
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.hide();
        crate::webview_memory::set_hidden(&main, true);
    }
}
/// Over once nothing has been running for a moment: one job often follows
/// another (a list of apps, a backup of several games).
async fn free(app: &AppHandle) {
    let mut quiet = 0;
    while quiet < 3 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        quiet = if work(app).is_empty() { quiet + 1 } else { 0 };
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_pages_words_are_understood() {
        let answer = |text: &str| serde_json::from_str::<Answer>(text).unwrap();
        assert_eq!([answer("\"stay\""), answer("\"whenDone\""), answer("\"now\"")], [Answer::Stay, Answer::WhenDone, Answer::Now]);
        let question = Question { why: Why::Update, work: vec!["Spotify Hub".into()] };
        assert_eq!(serde_json::to_value(question).unwrap(), serde_json::json!({ "why": "update", "work": ["Spotify Hub"] }));
    }
}
