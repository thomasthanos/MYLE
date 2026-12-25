//! What the updater is doing, for every window at once: the splash, the title
//! bar, Settings and the icon next to the clock all show this one state, sent
//! as `update-state` whenever it changes (and `update-progress` while bytes
//! come down). The pages only say what the user wants.
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};
use semver::Version;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{Notify, watch};
use super::feed::{self, Found};
use super::install::{self, Failure};
use super::stage::{self, Part, Waiting};
use super::log;
use crate::apps::Jobs;
use crate::download::CANCELLED;

/// How often MYLE looks for a newer version by itself while it is open.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// The same after a check that got no answer.
const RETRY_AFTER: Duration = Duration::from_secs(30 * 60);
/// How often the clock is looked at: a PC that slept past the hour is noticed
/// soon after it wakes.
const LOOK_EVERY: Duration = Duration::from_secs(5 * 60);
/// How much longer than its own window the start waits for the check: from
/// then on the user would only be waiting for the network, and the answer is
/// as good a moment later.
const START_GRACE: Duration = Duration::from_millis(300);
/// Long enough to read "Updated to …" on the splash.
const JUST_UPDATED: Duration = Duration::from_millis(700);
/// The Settings switch, in the app's registry key; on unless switched off.
const AUTOMATIC: &str = "UpdateAutomatically";
/// The window over which a download's speed is measured.
const SPEED_OVER: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// Nothing newer is known.
    #[default]
    None,
    /// There is a newer version; its setup is not here.
    Available,
    Downloading,
    Verifying,
    /// Its setup is here, in order, and waits for MYLE to restart.
    Ready,
    /// Windows asks an administrator to trust MYLE's publisher.
    Authorizing,
    Installing,
    /// The new version opens; this one closes once it is up.
    Restarting,
    /// The new version is in place but did not open: it does at the next start.
    Installed,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Doing {
    Check,
    Download,
    Install,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    during: Doing,
    text: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Release {
    version: String,
    size: u64,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    current: String,
    step: Step,
    /// Asking for something newer. What was found before stays on offer.
    checking: bool,
    release: Option<Release>,
    /// When a check was last answered, in Unix seconds.
    checked_at: Option<u64>,
    problem: Option<Problem>,
    /// New versions come down by themselves.
    automatic: bool,
    /// Put off by the user: it goes in at the next start, and nothing asks any more.
    later: bool,
    /// What MYLE finishes first, once the user chose to restart after it.
    waiting_for: Vec<String>,
    /// This version was put in place a moment ago.
    just_updated: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    downloaded: u64,
    total: Option<u64>,
    /// Bytes a second, once it has been measured.
    per_second: Option<u64>,
}

#[derive(Clone)]
pub struct Updater(Arc<Shared>);
struct Shared {
    state: watch::Sender<UpdateState>,
    progress: watch::Sender<Option<Progress>>,
    /// The newer version of the last check, until its setup is here.
    found: Mutex<Option<Found>>,
    /// The setup that is here.
    waiting: Mutex<Option<Waiting>>,
    /// One at a time: a check with its download, or an installation.
    lane: tokio::sync::Mutex<()>,
    cancel: AtomicBool,
    /// "Open MYLE now", on the splash.
    open_now: Notify,
    /// The splash waits for the update.
    holds_start: AtomicBool,
    /// When to look again.
    next_look: Mutex<SystemTime>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
fn unix_now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

impl Updater {
    pub(crate) fn new(current: &str, automatic: bool) -> Self {
        let state = UpdateState {
            current: current.into(),
            step: Step::None,
            checking: false,
            release: None,
            checked_at: None,
            problem: None,
            automatic,
            later: false,
            waiting_for: Vec::new(),
            just_updated: false,
        };
        Self(Arc::new(Shared {
            state: watch::Sender::new(state),
            progress: watch::Sender::new(None),
            found: Mutex::default(),
            waiting: Mutex::default(),
            lane: tokio::sync::Mutex::default(),
            cancel: AtomicBool::new(false),
            open_now: Notify::new(),
            holds_start: AtomicBool::new(false),
            next_look: Mutex::new(SystemTime::UNIX_EPOCH),
        }))
    }
    /// With the user's own choice of downloading by itself.
    pub(crate) fn from_settings() -> Self {
        Self::new(env!("CARGO_PKG_VERSION"), crate::startup::flag(AUTOMATIC, true))
    }
    fn state(&self) -> UpdateState {
        self.0.state.borrow().clone()
    }
    fn change(&self, change: impl FnOnce(&mut UpdateState)) {
        self.0.state.send_if_modified(|state| {
            let before = state.clone();
            change(state);
            *state != before
        });
    }
    fn step(&self, step: Step) {
        self.change(|state| state.step = step);
    }

    /// Asks `lookup` for the newest version and, when `fetch` says so, goes
    /// on to download it. Nothing happens while something else runs.
    async fn look(
        &self,
        lookup: impl Future<Output = Result<Option<Found>, String>>,
        fetch: bool,
    ) {
        let Ok(_lane) = self.0.lane.try_lock() else { return };
        // From here on it counts as looked for, whatever comes out: a failure is tried again sooner.
        *lock(&self.0.next_look) = SystemTime::now() + RETRY_AFTER;
        self.change(|state| state.checking = true);
        let answer = lookup.await;
        let download = self.answered(answer, fetch);
        if download {
            self.download().await;
        }
    }
    /// Takes a check's answer in; whether a download follows (then the state
    /// says so already, with no moment of "available" in between).
    fn answered(&self, answer: Result<Option<Found>, String>, fetch: bool) -> bool {
        let mut download = false;
        self.change(|state| {
            state.checking = false;
            let found = match answer {
                Ok(found) => found,
                Err(text) => {
                    state.problem = Some(Problem { during: Doing::Check, text });
                    return;
                }
            };
            *lock(&self.0.next_look) = SystemTime::now() + CHECK_EVERY;
            state.checked_at = Some(unix_now());
            if state.problem.as_ref().is_some_and(|problem| problem.during == Doing::Check) {
                state.problem = None;
            }
            let Some(found) = found else {
                // Withdrawn before it was downloaded. One that is here stays.
                if state.step == Step::Available {
                    (state.step, state.release, state.problem) = (Step::None, None, None);
                }
                return;
            };
            // The one that is here already, or an older one.
            if matches!(state.step, Step::Ready | Step::Installed)
                && state.release.as_ref().and_then(|release| Version::parse(&release.version).ok()).is_some_and(|here| here >= found.version)
            {
                return;
            }
            download = fetch;
            state.step = if fetch { Step::Downloading } else { Step::Available };
            state.release = Some(Release { version: found.version.to_string(), size: found.size });
            (state.problem, state.later) = (None, false);
            *lock(&self.0.found) = Some(found);
        });
        download
    }
    /// Downloads what the last check found. The lane is the caller's.
    async fn download(&self) {
        let Some(found) = lock(&self.0.found).clone() else { return };
        self.0.cancel.store(false, Ordering::Relaxed);
        self.change(|state| (state.step, state.problem) = (Step::Downloading, None));
        let speed = Mutex::new(Speed::new());
        let result = stage::fetch(
            &found,
            |part| match part {
                Part::Bytes(downloaded, total) => {
                    let per_second = lock(&speed).after(downloaded, Instant::now());
                    self.0.progress.send_replace(Some(Progress { downloaded, total, per_second }));
                }
                Part::Checking => self.step(Step::Verifying),
            },
            || self.0.cancel.load(Ordering::Relaxed),
        )
        .await;
        self.fetched(result);
    }
    fn fetched(&self, result: Result<Waiting, String>) {
        self.0.progress.send_replace(None);
        self.change(|state| match result {
            Ok(waiting) => {
                log(&format!("version {} is here", waiting.version));
                *lock(&self.0.found) = None;
                *lock(&self.0.waiting) = Some(waiting);
                state.step = Step::Ready;
            }
            Err(error) if error == CANCELLED => state.step = Step::Available,
            Err(text) => {
                log(&format!("download failed: {text}"));
                state.step = Step::Available;
                state.problem = Some(Problem { during: Doing::Download, text });
            }
        });
    }
    /// A setup that is here since an earlier run.
    fn found_waiting(&self, waiting: Waiting) {
        self.change(|state| {
            state.step = Step::Ready;
            state.release = Some(Release { version: waiting.version.clone(), size: waiting.size });
        });
        *lock(&self.0.waiting) = Some(waiting);
    }
    /// Puts the setup that waits in place and restarts. It only comes back
    /// when that did not work, and the state says why.
    async fn install(&self, app: &AppHandle) -> Result<(), String> {
        let Ok(_lane) = self.0.lane.try_lock() else { return Err("The updater is busy. Try again in a moment.".into()) };
        self.change(|state| state.waiting_for.clear());
        if self.state().step == Step::Installed {
            let exe = install::installed_exe().ok_or("MYLE's program could not be found.")?;
            self.step(Step::Restarting);
            return self.ended(install::hand_over(app, &exe).await.map_err(Failure::NotOpened));
        }
        let Some(waiting) = lock(&self.0.waiting).clone() else { return Err("There is no update to install.".into()) };
        // The lane of the installers and of what cleans or restarts this PC.
        let exclusive = app.state::<Jobs>().start_exclusive("application-update")?;
        self.change(|state| (state.step, state.problem) = (Step::Installing, None));
        #[cfg(debug_assertions)]
        if super::demo::mode().is_some() {
            let _exclusive = exclusive;
            return self.ended(super::demo::install(|step| self.step(step)).await);
        }
        let setup = match stage::open(&waiting).await {
            Ok(setup) => setup,
            Err(text) => {
                self.unusable(text.clone());
                return Err(text);
            }
        };
        self.ended(install::run(app, setup, exclusive, |step| self.step(step)).await)
    }
    /// What waited is damaged, or is not what it should be: it goes, and is
    /// downloaded anew when the user tries again.
    fn unusable(&self, text: String) {
        log(&format!("the waiting update was refused: {text}"));
        *lock(&self.0.waiting) = None;
        stage::discard();
        self.change(|state| {
            state.step = Step::None;
            state.release = None;
            state.problem = Some(Problem { during: Doing::Download, text });
        });
    }
    fn ended(&self, result: Result<(), Failure>) -> Result<(), String> {
        let Err(failure) = result else { return Ok(()) };
        let (step, text) = match failure {
            Failure::Declined => {
                if let Some(waiting) = lock(&self.0.waiting).as_mut() {
                    stage::set_declined(waiting);
                }
                (Step::Ready, crate::publisher_offer::APPROVAL_REQUIRED.to_string())
            }
            Failure::NotInstalled(text) => (Step::Ready, text),
            Failure::StillRunning => {
                (Step::Installing, "The setup takes longer than it should. MYLE can stay open: it restarts when the setup is done.".into())
            }
            Failure::NotOpened(text) => (Step::Installed, text),
        };
        log(&format!("not installed: {text}"));
        self.change(|state| {
            state.step = step;
            state.problem = Some(Problem { during: Doing::Install, text: text.clone() });
        });
        Err(text)
    }
    fn busy(&self) -> bool {
        self.0.lane.try_lock().is_err()
    }
}

/// How fast bytes come in, smoothed over the last moments.
struct Speed {
    since: Instant,
    bytes: u64,
    per_second: Option<f64>,
}
impl Speed {
    fn new() -> Self {
        Self { since: Instant::now(), bytes: 0, per_second: None }
    }
    fn after(&mut self, downloaded: u64, now: Instant) -> Option<u64> {
        let passed = now.saturating_duration_since(self.since);
        if passed >= SPEED_OVER {
            let latest = downloaded.saturating_sub(self.bytes) as f64 / passed.as_secs_f64();
            self.per_second = Some(self.per_second.map_or(latest, |before| before * 0.65 + latest * 0.35));
            (self.since, self.bytes) = (now, downloaded);
        }
        self.per_second.map(|speed| speed as u64)
    }
}

/// Whether Windows counts the connection as one that is paid for by use:
/// nothing comes down by itself there.
fn metered() -> bool {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let cost = NetworkInformation::GetInternetConnectionProfile().and_then(|profile| profile.GetConnectionCost());
    cost.and_then(|cost| cost.NetworkCostType()).is_ok_and(|cost| cost == NetworkCostType::Fixed || cost == NetworkCostType::Variable)
}

/// Looks for a newer version now and, unless the user or the connection has
/// something against it, brings it.
async fn look(app: &AppHandle) {
    let updater = app.state::<Updater>().inner().clone();
    let current = app.package_info().version.clone();
    let fetch = updater.state().automatic && !tauri::async_runtime::spawn_blocking(metered).await.unwrap_or(true);
    updater.look(feed::newest(&current), fetch).await;
}

/// Sends every change to the windows and to the icon next to the clock, and
/// keeps looking for new versions as long as MYLE is open.
pub(crate) fn start(app: &AppHandle) {
    let updater = app.state::<Updater>().inner().clone();
    let (mut state, mut progress) = (updater.0.state.subscribe(), updater.0.progress.subscribe());
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        while state.changed().await.is_ok() {
            let now = state.borrow_and_update().clone();
            let _ = handle.emit("update-state", &now);
            let ready = matches!(now.step, Step::Ready | Step::Installed);
            crate::tray::offer_update(&handle, now.release.filter(|_| ready).map(|release| release.version));
        }
    });
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        while progress.changed().await.is_ok() {
            let now = *progress.borrow_and_update();
            let _ = handle.emit("update-progress", now);
        }
    });
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            let next = *lock(&updater.0.next_look);
            let now = SystemTime::now();
            // A clock that was set back must not put the next look off for good.
            if now >= next || next.duration_since(now).is_ok_and(|wait| wait > CHECK_EVERY) {
                look(&handle).await;
            }
        }
    });
}

/// From the first moment of the start, while the main window loads behind the
/// splash: a setup that waited goes in, or a newer version is looked for. It
/// returns when MYLE may open.
pub(crate) async fn at_startup(app: &AppHandle) {
    let updater = app.state::<Updater>().inner().clone();
    if super::just_updated() {
        updater.change(|state| (state.just_updated, state.checked_at) = (true, Some(unix_now())));
        *lock(&updater.0.next_look) = SystemTime::now() + CHECK_EVERY;
        tauri::async_runtime::spawn_blocking(stage::discard);
        tokio::time::sleep(JUST_UPDATED).await;
        return;
    }
    let current = app.package_info().version.clone();
    let waiting = tauri::async_runtime::spawn_blocking(move || stage::waiting(&current)).await.ok().flatten();
    if let Some(waiting) = waiting {
        let declined = waiting.declined;
        updater.found_waiting(waiting);
        if !declined && updater.install_at_start(app).await {
            return std::future::pending().await;
        }
    }
    let mut state = updater.0.state.subscribe();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move { look(&handle).await });
    // Opened by Windows at sign-in, out of the way: nobody waits at the splash.
    if crate::startup::launched_at_sign_in() && crate::startup::start_minimized() {
        return;
    }
    let ready_to_open = async {
        crate::opening::MAIN_DRAWN.notified().await;
        tokio::time::sleep(START_GRACE).await;
    };
    let answered = |state: &UpdateState| !state.checking && (state.checked_at.is_some() || state.problem.is_some());
    let coming = tokio::select! {
        biased;
        state = state.wait_for(answered) => state.is_ok_and(|state| state.step == Step::Downloading),
        _ = ready_to_open => false,
    };
    if !coming {
        return;
    }
    updater.0.holds_start.store(true, Ordering::Relaxed);
    let arrived = tokio::select! {
        state = state.wait_for(|state| !matches!(state.step, Step::Downloading | Step::Verifying)) => {
            state.is_ok_and(|state| state.step == Step::Ready)
        }
        _ = updater.0.open_now.notified() => false,
    };
    updater.0.holds_start.store(false, Ordering::Relaxed);
    if arrived && updater.install_at_start(app).await {
        std::future::pending().await
    }
}
impl Updater {
    /// Whether the new version took over: then this copy is on its way out.
    async fn install_at_start(&self, app: &AppHandle) -> bool {
        self.0.holds_start.store(true, Ordering::Relaxed);
        // The check that brought it may still be putting its things away.
        drop(self.0.lane.lock().await);
        let done = self.install(app).await.is_ok();
        if !done {
            self.0.holds_start.store(false, Ordering::Relaxed);
        }
        done
    }
}

/// A setup that took too long has ended after all.
pub(super) fn ended_late(app: &AppHandle, result: Result<(), Failure>) {
    let _ = app.state::<Updater>().ended(result);
}
/// The splash waits for an update: it is not a start that hangs.
pub(crate) fn holds_start(app: &AppHandle) -> bool {
    app.state::<Updater>().0.holds_start.load(Ordering::Relaxed)
}
/// Files of MYLE's are being swapped: this PC must not be restarted now.
pub(crate) fn is_updating(app: &AppHandle) -> bool {
    matches!(app.state::<Updater>().state().step, Step::Authorizing | Step::Installing | Step::Restarting)
}
/// "Restart when it is done": says what it waits for until `free` is over,
/// then restarts. The user can still change their mind (`update_later`).
pub(crate) async fn install_when_free(app: &AppHandle, work: Vec<String>, free: impl Future<Output = ()>) {
    let updater = app.state::<Updater>().inner().clone();
    updater.change(|state| state.waiting_for = work);
    let mut state = updater.0.state.subscribe();
    let go = tokio::select! {
        _ = free => true,
        _ = state.wait_for(|state| state.waiting_for.is_empty()) => false,
    };
    if go {
        let _ = updater.install(app).await;
    }
}

#[tauri::command]
pub fn update_get(updater: State<'_, Updater>) -> UpdateState {
    updater.state()
}
/// Looks for a newer version because the user asked.
#[tauri::command]
pub async fn update_look(app: AppHandle) {
    look(&app).await;
}
/// Does again what did not work, or the next thing there is to do.
#[tauri::command]
pub async fn update_retry(app: AppHandle, updater: State<'_, Updater>) -> Result<(), String> {
    let updater = updater.inner().clone();
    match updater.state().step {
        Step::Ready | Step::Installed => update_install(app).await,
        Step::Available => {
            // The user asked for it: on any connection.
            let Ok(_lane) = updater.0.lane.try_lock() else { return Ok(()) };
            updater.download().await;
            Ok(())
        }
        Step::None => {
            look(&app).await;
            Ok(())
        }
        _ => Ok(()),
    }
}
#[tauri::command]
pub fn update_cancel(updater: State<'_, Updater>) {
    updater.0.cancel.store(true, Ordering::Relaxed);
}
/// "Restart now". While MYLE works on something the page asks first
/// (`leaving`).
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    if !crate::leaving::may_go(&app, crate::leaving::Why::Update) {
        return Ok(());
    }
    let updater = app.state::<Updater>().inner().clone();
    updater.change(|state| state.later = false);
    updater.install(&app).await
}
/// "At next start".
#[tauri::command]
pub fn update_later(updater: State<'_, Updater>) {
    updater.change(|state| {
        state.later = true;
        state.waiting_for.clear();
    });
}
#[tauri::command]
pub async fn update_set_automatic(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::startup::set_flag(AUTOMATIC, enabled)?;
    let updater = app.state::<Updater>().inner().clone();
    updater.change(|state| state.automatic = enabled);
    if enabled && updater.state().step == Step::Available && !updater.busy() {
        tauri::async_runtime::spawn(async move { look(&app).await });
    }
    Ok(())
}
/// "Open MYLE now", on the splash: the download goes on behind the window.
#[tauri::command]
pub fn update_open_now(updater: State<'_, Updater>) {
    updater.0.open_now.notify_one();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(version: &str) -> Found {
        Found { version: Version::parse(version).unwrap(), url: String::new(), size: 1000, sha256: String::new() }
    }
    fn waiting(version: &str) -> Waiting {
        serde_json::from_value(serde_json::json!({ "version": version, "size": 1000, "sha256": "", "folder": "" })).unwrap()
    }
    fn offered(updater: &Updater) -> (Step, Option<String>) {
        let state = updater.state();
        (state.step, state.release.map(|release| release.version))
    }
    #[tokio::test]
    async fn a_check_says_what_there_is_and_never_offers_it_twice() {
        let updater = Updater::new("1.0.0", false);
        updater.look(async { Ok(None) }, false).await;
        let state = updater.state();
        assert!(state.step == Step::None && state.checked_at.is_some() && !state.checking);
        updater.look(async { Ok(Some(found("1.1.0"))) }, false).await;
        assert_eq!(offered(&updater), (Step::Available, Some("1.1.0".into())));
        // Withdrawn before it was downloaded.
        updater.look(async { Ok(None) }, false).await;
        assert_eq!(offered(&updater), (Step::None, None));
        // Here already: a check that finds it again changes nothing, "later" included.
        updater.found_waiting(waiting("1.1.0"));
        updater.change(|state| state.later = true);
        for answer in [Ok(Some(found("1.1.0"))), Ok(None), Err("offline".into())] {
            updater.look(async { answer }, true).await;
            assert_eq!(offered(&updater), (Step::Ready, Some("1.1.0".into())));
            assert!(updater.state().later);
        }
        // Something newer still takes its place.
        assert!(updater.answered(Ok(Some(found("1.2.0"))), true));
        assert_eq!(offered(&updater), (Step::Downloading, Some("1.2.0".into())));
        assert!(!updater.state().later);
    }
    #[tokio::test]
    async fn a_check_without_an_answer_is_tried_again_sooner() {
        let updater = Updater::new("1.0.0", true);
        let wait = || lock(&updater.0.next_look).duration_since(SystemTime::now()).unwrap();
        updater.look(async { Err("offline".into()) }, true).await;
        let state = updater.state();
        assert_eq!(state.problem, Some(Problem { during: Doing::Check, text: "offline".into() }));
        assert!(state.checked_at.is_none() && wait() <= RETRY_AFTER);
        updater.look(async { Ok(None) }, true).await;
        assert!(updater.state().problem.is_none() && wait() > RETRY_AFTER);
    }
    #[tokio::test]
    async fn only_one_thing_runs_at_a_time() {
        let updater = Updater::new("1.0.0", true);
        let (answer, pending) = tokio::sync::oneshot::channel::<()>();
        let first = updater.clone();
        let running = tokio::spawn(async move {
            first.look(async { pending.await.unwrap(); Ok(None) }, false).await;
        });
        let mut state = updater.0.state.subscribe();
        state.wait_for(|state| state.checking).await.unwrap();
        assert!(updater.busy());
        updater.look(async { panic!("a second check while one runs") }, false).await;
        answer.send(()).unwrap();
        running.await.unwrap();
        assert!(!updater.busy() && !updater.state().checking);
    }
    #[test]
    fn a_download_ends_ready_stopped_or_with_a_reason() {
        let updater = Updater::new("1.0.0", true);
        assert!(updater.answered(Ok(Some(found("1.1.0"))), true));
        updater.fetched(Err(CANCELLED.into()));
        assert_eq!(updater.state().step, Step::Available);
        assert!(updater.state().problem.is_none(), "the user stopped it");
        updater.fetched(Err("no room".into()));
        assert_eq!(updater.state().problem.unwrap().during, Doing::Download);
        updater.fetched(Ok(waiting("1.1.0")));
        assert_eq!(offered(&updater), (Step::Ready, Some("1.1.0".into())));
        assert!(lock(&updater.0.waiting).is_some() && lock(&updater.0.found).is_none());
    }
    #[test]
    fn a_failed_installation_says_what_can_still_be_done() {
        let updater = Updater::new("1.0.0", true);
        updater.found_waiting(waiting("1.1.0"));
        for (failure, step) in [
            (Failure::NotInstalled("setup closed".into()), Step::Ready),
            (Failure::Declined, Step::Ready),
            (Failure::StillRunning, Step::Installing),
            (Failure::NotOpened("it closed at once".into()), Step::Installed),
        ] {
            assert!(updater.ended(Err(failure)).is_err());
            let state = updater.state();
            assert_eq!(state.step, step);
            assert_eq!(state.problem.unwrap().during, Doing::Install);
        }
        assert!(lock(&updater.0.waiting).as_ref().unwrap().declined);
        assert!(updater.ended(Ok(())).is_ok());
    }
    #[test]
    fn the_speed_is_measured_over_a_moment_and_smoothed() {
        let mut speed = Speed::new();
        let start = speed.since;
        assert_eq!(speed.after(50_000, start + Duration::from_millis(100)), None);
        assert_eq!(speed.after(500_000, start + Duration::from_millis(500)), Some(1_000_000));
        let next = speed.after(500_000, start + Duration::from_millis(1000)).unwrap();
        assert!((600_000..700_000).contains(&next), "it slows down, not at once to nothing: {next}");
    }
    #[test]
    fn the_pages_get_it_in_their_own_words() {
        let updater = Updater::new("1.0.0", true);
        updater.answered(Ok(Some(found("1.1.0"))), true);
        let state = serde_json::to_value(updater.state()).unwrap();
        assert_eq!(state["step"], "downloading");
        assert_eq!(state["release"], serde_json::json!({ "version": "1.1.0", "size": 1000 }));
        assert_eq!(state["waitingFor"], serde_json::json!([]));
        assert_eq!(state["justUpdated"], false);
        updater.fetched(Err("no room".into()));
        assert_eq!(serde_json::to_value(updater.state()).unwrap()["problem"], serde_json::json!({ "during": "download", "text": "no room" }));
        let progress = Progress { downloaded: 5, total: Some(10), per_second: None };
        assert_eq!(serde_json::to_value(progress).unwrap(), serde_json::json!({ "downloaded": 5, "total": 10, "perSecond": null }));
    }
}
