//! When the dashboard rests, and when it opens by itself.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use super::screens::{self, Pick};
use super::{CHANGED, Dashboard, guard, is_open, owner, store, window};

/// Out of sight for this long, it stops measuring and drawing.
const REST_AFTER: Duration = Duration::from_secs(2);
/// A screen may take a while after signing in.
const SCREEN_WAIT: Duration = Duration::from_secs(60);
/// How long the version before an update may take to put its things away.
const OLD_VERSION_WAIT: Duration = Duration::from_secs(30);
/// Given to the version an update has just put in place: `panel:<process>` or
/// `window:<process>`, what was open and in which process.
const REOPEN: &str = "--touch-dashboard=";

static IN_SIGHT: AtomicBool = AtomicBool::new(true);
static RESTING: AtomicBool = AtomicBool::new(false);
/// Every change has its number: a rest that was due before a later one is off.
static CHANGE: AtomicU64 = AtomicU64::new(0);

pub(super) fn resting() -> bool {
    RESTING.load(Ordering::SeqCst)
}
/// A new window begins awake.
pub(super) fn wake() {
    CHANGE.fetch_add(1, Ordering::SeqCst);
    IN_SIGHT.store(true, Ordering::SeqCst);
    RESTING.store(false, Ordering::SeqCst);
}
/// The window can be seen, or not. Called with every change of the window; only a new answer counts.
pub(crate) fn in_sight(window: &WebviewWindow, seen: bool) {
    if IN_SIGHT.swap(seen, Ordering::SeqCst) == seen {
        return;
    }
    let mine = CHANGE.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = window.emit_to("main", CHANGED, ());
    if seen {
        if RESTING.swap(false, Ordering::SeqCst) {
            crate::webview_memory::rest(window, false);
            let state = window.state::<Dashboard>();
            state.feed.say_now();
            state.discord.tell(window.app_handle());
        }
        return;
    }
    let window = window.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(REST_AFTER).await;
        if CHANGE.load(Ordering::SeqCst) == mine {
            RESTING.store(true, Ordering::SeqCst);
            crate::webview_memory::rest(&window, true);
        }
    });
}

/// For the version that takes over after an update, if the dashboard is open.
pub(crate) fn reopen_argument(app: &AppHandle) -> Option<String> {
    is_open(app).then(|| format!("{REOPEN}{}:{}", if guard::installed() { "panel" } else { "window" }, std::process::id()))
}
#[derive(Debug, PartialEq)]
struct Reopen {
    panel: bool,
    /// The version before.
    after: u32,
}
fn reopen(mut arguments: impl Iterator<Item = String>) -> Option<Reopen> {
    let given = arguments.find_map(|argument| argument.strip_prefix(REOPEN).map(str::to_owned))?;
    let (kind, process) = given.split_once(':')?;
    let panel = match kind {
        "panel" => true,
        "window" => false,
        _ => return None,
    };
    Some(Reopen { panel, after: process.parse().ok()? })
}
/// MYLE has started: the dashboard opens too, if it was open before an update
/// or is to open with Windows.
pub(crate) fn begin(app: &AppHandle) {
    super::discord::begin(app);
    let reopen = reopen(crate::arguments());
    if reopen.is_none() && !(crate::startup::launched_at_sign_in() && store::load().open_with_windows) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(reopen) = &reopen {
            // Two dashboards at once would be in each other's way.
            crate::processes::wait_for_end(reopen.after, OLD_VERSION_WAIT);
        }
        let until = Instant::now() + SCREEN_WAIT;
        loop {
            // Opened by hand meanwhile, or not the owner's any more.
            if is_open(&app) || !owner(&app) {
                return;
            }
            let settings = store::load();
            let screen = match screens::pick(&screens::all(), settings.screen.as_deref(), settings.last.as_deref()) {
                Pick::One(screen) => Some(screen),
                // It was an ordinary window before. Otherwise nobody asked for one, so none opens over what they do.
                Pick::None if reopen.as_ref().is_some_and(|reopen| !reopen.panel) => None,
                _ if Instant::now() < until => {
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
                _ => return,
            };
            if let Err(error) = window::open_on(&app, screen) {
                crate::crash_log::note("Touch Dashboard", &error);
            }
            return;
        }
    });
}

/// The switch "Open with Windows". MYLE itself has to start with Windows for it.
pub(super) async fn set_open_with_windows(on: bool) -> Result<(), String> {
    let starts = crate::startup::enabled();
    if on && !crate::startup::starts_this_one() {
        return Err("Only the installed MYLE can open the dashboard with Windows.".into());
    }
    if on && !starts {
        crate::startup::startup_set_enabled(true).await?;
    } else if !on && starts && store::load().made_startup {
        crate::startup::startup_set_enabled(false).await?;
    }
    store::change(|settings| {
        settings.made_startup = on && (settings.made_startup || !starts);
        settings.open_with_windows = on;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_version_is_told_what_was_open() {
        let asked = |argument: &str| reopen(["MYLE.exe", "--just-updated", argument].map(String::from).into_iter());
        assert_eq!(asked("--touch-dashboard=panel:4711"), Some(Reopen { panel: true, after: 4711 }));
        assert_eq!(asked("--touch-dashboard=window:12"), Some(Reopen { panel: false, after: 12 }));
        for nothing in ["--touch-dashboard=", "--touch-dashboard=panel:", "--touch-dashboard=door:1", "--autostart"] {
            assert_eq!(asked(nothing), None, "{nothing}");
        }
    }
}
