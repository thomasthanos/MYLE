//! The readings on their way to the page: once a second, only the parts of
//! the PC it shows, and none while nobody can see it.
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use myle_sensors::{Kind, Metric, Moment, Sensors, Shown};
use super::fans::Names;
use super::profiles::{self, Layouts};
use super::store::{self, Options};
use super::{Dashboard, close, guard, life, owner, trace};

/// The first look at a counter has nothing to measure from, so the first
/// numbers are there a moment after the parts are asked for; some need two.
const MOMENT: Duration = Duration::from_millis(300);
const MOMENTS: u32 = 2;

#[derive(Default)]
pub(super) struct Feed(Mutex<Option<Open>>);
/// While the window is there.
struct Open {
    sensors: Arc<Sensors>,
    /// The parts the page shows.
    kinds: Vec<Kind>,
    /// Spoken to, the feed sends what there is at once. It ends when this is dropped.
    tell: mpsc::Sender<()>,
}
impl Feed {
    fn open(&self) -> MutexGuard<'_, Option<Open>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
    pub(super) fn say_now(&self) {
        if let Some(open) = self.open().as_ref() {
            let _ = open.tell.send(());
        }
    }
    /// The window is gone, and with it everything that reads.
    pub(super) fn end(&self) {
        *self.open() = None;
    }
    /// A page that was loaded anew takes the place of the one before, and goes on with its five minutes.
    fn begin(&self, kinds: Vec<Kind>, pace: Duration) -> (Arc<Sensors>, mpsc::Receiver<()>) {
        let (tell, told) = mpsc::channel();
        let mut open = self.open();
        let sensors: Arc<Sensors> = open.take().map_or_else(Default::default, |open| open.sensors);
        sensors.set_pace(pace);
        sensors.want(&kinds);
        *open = Some(Open { sensors: sensors.clone(), kinds, tell });
        (sensors, told)
    }
    fn show(&self, kinds: Vec<Kind>) {
        if let Some(open) = self.open().as_mut() {
            if !life::resting() {
                open.sensors.want(&kinds);
            }
            open.kinds = kinds;
            let _ = open.tell.send(());
        }
    }
    /// Seen again after a rest, or not seen any more.
    fn rest(&self, rest: bool) {
        if let Some(open) = self.open().as_ref() {
            open.sensors.want(if rest { &[] } else { &open.kinds });
        }
    }
}

/// Once a second, and whenever something of it changes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Now {
    devices: Vec<Shown>,
    /// What the user calls the fans on the board.
    fans: Names,
    /// The profile that is to be shown, and how often they have changed.
    profile: u32,
    layouts: u32,
    editing: bool,
    took_focus: bool,
    called: u32,
    trial: Option<trace::Trial>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Begin {
    /// On a touch screen, beside a game; otherwise an ordinary window.
    on_panel: bool,
    /// A debug build: the page shows what the trials need.
    trial: bool,
    options: Options,
    layouts: Layouts,
}
/// The page is there, or there again, and says what it shows.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_feed(app: AppHandle, state: State<'_, Dashboard>, kinds: Vec<Kind>, feed: Channel<Now>) -> Result<Begin, String> {
    let options = store::load().options.within_bounds();
    super::sensors::begin();
    let (sensors, told) = state.feed.begin(kinds, options.pace());
    let layouts = profiles::layouts(&app);
    std::thread::Builder::new()
        .name("touch-readings".into())
        .spawn(move || send(&app, &sensors, &feed, &told))
        .map_err(|error| error.to_string())?;
    trace::begin();
    Ok(Begin { on_panel: guard::installed(), trial: cfg!(debug_assertions), options, layouts })
}
fn send(app: &AppHandle, sensors: &Sensors, feed: &Channel<Now>, told: &mpsc::Receiver<()>) {
    let state = app.state::<Dashboard>();
    // How many moments are left. What changes may ask for parts that were not read before, as the beginning does.
    let mut soon = MOMENTS;
    loop {
        // Nobody looks: nothing is read until somebody does.
        if life::resting() {
            state.feed.rest(true);
            while life::resting() {
                if told.recv().is_err() {
                    return;
                }
            }
            state.feed.rest(false);
            soon = MOMENTS;
        }
        // Signing out closes it at once; this is for a verdict that ran out while it was open.
        if !owner(app) {
            return close(app);
        }
        let (profile, layouts) = state.profiles.now(app);
        let now = Now {
            devices: sensors.now(),
            fans: state.fans.names(),
            profile,
            layouts,
            editing: guard::editing(),
            took_focus: guard::took_focus(),
            called: state.called.load(Ordering::SeqCst),
            trial: trace::trial(),
        };
        if feed.send(now).is_err() {
            return;
        }
        soon = match told.recv_timeout(if soon > 0 { MOMENT } else { sensors.until_next() }) {
            Ok(()) => MOMENTS,
            Err(mpsc::RecvTimeoutError::Timeout) => soon.saturating_sub(1),
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
    }
}

/// The five minutes of one reading, the oldest first: seconds ago, the mean, the highest.
#[tauri::command]
pub(crate) fn touch_dashboard_history(state: State<'_, Dashboard>, kind: Kind, device: String, metric: Metric) -> Vec<Moment> {
    state.feed.open().as_ref().map(|open| open.sensors.history(kind, &device, metric)).unwrap_or_default()
}
/// The page turned to another view.
#[tauri::command]
pub(crate) fn touch_dashboard_show(state: State<'_, Dashboard>, kinds: Vec<Kind>) {
    state.feed.show(kinds);
}
/// Something was chosen on the dashboard. It counts at once, and the next time.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_set_options(state: State<'_, Dashboard>, options: Options) -> Result<(), String> {
    let options = options.within_bounds();
    if let Some(open) = state.feed.open().as_ref() {
        open.sensors.set_pace(options.pace());
    }
    store::change(|settings| settings.options = options.clone())?;
    state.discord.chosen(&options);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_is_loaded_anew_goes_on_with_what_was_read() {
        let feed = Feed::default();
        feed.say_now();
        let (first, told) = feed.begin(vec![Kind::Memory], Duration::from_secs(1));
        feed.say_now();
        assert_eq!(told.recv(), Ok(()));
        let (again, told_again) = feed.begin(vec![Kind::Memory, Kind::Volume], Duration::from_secs(1));
        assert!(Arc::ptr_eq(&first, &again), "the same readings");
        assert!(told.recv().is_err(), "the page before is told nothing more");
        drop(first);
        feed.end();
        assert!(told_again.recv().is_err());
        assert_eq!(Arc::strong_count(&again), 1, "nothing reads on after the window");
    }
}
